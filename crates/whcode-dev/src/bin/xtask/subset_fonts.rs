//! GUI 运行时字体子集生成（T457／FR-828，迁移自 `.github/scripts/subset-fonts.py`）。
//!
//! 字符集 = ASCII／Latin-1／通用标点与符号区 + GB2312 全量 + 仓库文本里出现的非 ASCII
//! 字符（i18n、源码字符串、文档），保证界面与常见内容不缺字；子集外的生僻字由系统字体
//! 回退（FR-716）。生成物入库，日常构建不需要本命令。
//!
//! 格式支持：`allsorts`（纯 Rust，Apache-2.0／MIT）按字形裁剪 TrueType 与 CFF 轮廓并
//! 保留可渲染的 `cmap`；CFF 输入仍输出 OTF（不转轮廓，避免体积膨胀）。字符→字形映射
//! 由 `ttf-parser` 完成。`--check` 只比较派生结果与入库产物，用于漂移审计。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// 完整字体（相对 `assets/fonts`）→ 子集文件名。
const FONTS: [(&str, &str); 4] = [
    ("source/inter/Inter-Regular.ttf", "Inter-Regular.subset.ttf"),
    (
        "source/noto-sans-sc/NotoSansCJKsc-Regular.otf",
        "NotoSansCJKsc-Regular.subset.otf",
    ),
    (
        "source/jetbrains-mono/JetBrainsMono-Regular.ttf",
        "JetBrainsMono-Regular.subset.ttf",
    ),
    (
        "source/sarasa-mono-sc/SarasaMonoSC-Regular.ttf",
        "SarasaMonoSC-Regular.subset.ttf",
    ),
];

/// 固定包含的码位区间。
const RANGES: [(u32, u32); 12] = [
    (0x0020, 0x007E), // ASCII
    (0x00A0, 0x00FF), // Latin-1
    (0x2000, 0x206F), // 通用标点
    (0x20A0, 0x20CF), // 货币符号
    (0x2100, 0x214F), // 字母式符号
    (0x2190, 0x21FF), // 箭头
    (0x2200, 0x22FF), // 数学运算符
    (0x2500, 0x257F), // 制表符
    (0x25A0, 0x25FF), // 几何图形
    (0x2600, 0x27BF), // 杂项/装饰符号
    (0x3000, 0x303F), // CJK 标点
    (0xFF00, 0xFFEF), // 全角字符
];

/// `subset-fonts` 子命令入口。
///
/// # Errors
///
/// 源字体缺失（返回退出码 2）、字体解析／子集化失败、写入失败或 `--check` 发现漂移时
/// 返回错误文本。
pub(crate) fn run(root: &Path, args: &[String]) -> Result<i32, String> {
    let mut out_dir = root.join("crates/whcode-gui/assets/fonts");
    let mut check = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--out" => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err("--out 需要目录参数".to_string());
                };
                out_dir = PathBuf::from(value);
            }
            "--check" => check = true,
            other => return Err(format!("未知参数：{other}（可用：--out <目录> --check）")),
        }
        index += 1;
    }

    let points = codepoints(root);
    println!("字符集：{} 个码位（含 GB2312 与仓库文本）", points.len());

    let mut missing = Vec::new();
    let mut total = 0_u64;
    for (source_rel, target_name) in FONTS {
        let source = root.join("assets/fonts").join(source_rel);
        if !source.is_file() {
            missing.push(source);
            continue;
        }
        let data = std::fs::read(&source)
            .map_err(|err| format!("读取源字体 {} 失败：{err}", source.display()))?;
        let subset = subset_font(&data, &points)
            .map_err(|err| format!("{} 子集化失败：{err}", source.display()))?;
        verify_format(&subset, target_name)?;
        let target = out_dir.join(target_name);
        if check {
            match std::fs::read(&target) {
                Ok(existing) if existing == subset => {}
                Ok(_) => {
                    return Err(format!(
                        "{}：与当前字符集派生结果不一致（修复：cargo run -p whcode-dev --bin whcode-xtask -- subset-fonts）",
                        display(root, &target)
                    ));
                }
                Err(_) => {
                    return Err(format!(
                        "{}：缺失（修复：cargo run -p whcode-dev --bin whcode-xtask -- subset-fonts）",
                        display(root, &target)
                    ));
                }
            }
        } else {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| format!("创建目录 {} 失败：{err}", parent.display()))?;
            }
            std::fs::write(&target, &subset)
                .map_err(|err| format!("写入 {} 失败：{err}", target.display()))?;
        }
        let size = u64::try_from(subset.len()).unwrap_or(u64::MAX);
        total = total.saturating_add(size);
        println!(
            "{target_name}: {:.2} MiB",
            f64::from(u32::try_from(size).unwrap_or(u32::MAX)) / 1024.0 / 1024.0
        );
    }

    if !missing.is_empty() {
        for path in &missing {
            println!("缺少完整字体：{}", path.display());
        }
        return Ok(2);
    }
    println!(
        "子集合计：{:.2} MiB",
        f64::from(u32::try_from(total).unwrap_or(u32::MAX)) / 1024.0 / 1024.0
    );
    Ok(0)
}

/// 校验子集输出与目标扩展名一致，避免“CFF 内容写成 .ttf”这类静默错配。
fn verify_format(data: &[u8], target_name: &str) -> Result<(), String> {
    let sfnt = data.get(..4).unwrap_or_default();
    if target_name.ends_with(".otf") && sfnt != b"OTTO" {
        return Err(format!(
            "{target_name} 期望 CFF 轮廓（OTTO），实际输出不是 OTF；请检查 fontcull 版本行为"
        ));
    }
    if target_name.ends_with(".ttf")
        && sfnt != [0x00_u8, 0x01, 0x00, 0x00].as_slice()
        && sfnt != b"true"
    {
        return Err(format!(
            "{target_name} 期望 TrueType 轮廓，实际输出不是 TTF；请检查 fontcull 版本行为"
        ));
    }
    Ok(())
}

/// 按字符集裁剪字体：字符→字形映射由 `ttf-parser`，轮廓子集化由 `allsorts`。
fn subset_font(data: &[u8], points: &[u32]) -> Result<Vec<u8>, String> {
    use allsorts::binary::read::ReadScope;
    use allsorts::font_data::FontData;
    use allsorts::subset::{CmapTarget, SubsetProfile};

    let face = ttf_parser::Face::parse(data, 0).map_err(|err| format!("字体解析失败：{err}"))?;
    let mut glyphs: Vec<u16> = points
        .iter()
        .filter_map(|codepoint| {
            char::from_u32(*codepoint)
                .and_then(|ch| face.glyph_index(ch))
                .map(|glyph| glyph.0)
        })
        .collect();
    glyphs.push(0); // .notdef 必须保留
    glyphs.sort_unstable();
    glyphs.dedup();

    let scope = ReadScope::new(data);
    let font_data: FontData<'_> = scope
        .read::<FontData<'_>>()
        .map_err(|err| format!("字体表读取失败：{err}"))?;
    let provider = font_data
        .table_provider(0)
        .map_err(|err| format!("字体表提供器失败：{err}"))?;
    let subset = allsorts::subset::subset(
        &provider,
        &glyphs,
        &SubsetProfile::Minimal,
        CmapTarget::Unicode,
    )
    .map_err(|err| format!("轮廓子集化失败：{err}"))?;
    let output =
        ttf_parser::Face::parse(&subset, 0).map_err(|err| format!("子集解析失败：{err}"))?;
    let mut missing = 0;
    for codepoint in points {
        let Some(ch) = char::from_u32(*codepoint) else {
            continue;
        };
        if face.glyph_index(ch).is_some() && output.glyph_index(ch).is_none() {
            missing += 1;
        }
    }
    if missing > 0 {
        return Err(format!("子集丢失 {missing} 个源字符的字形（字符集未保留）"));
    }
    Ok(subset)
}

/// 字符集：固定区间 + GB2312 全量 + 仓库文本实际字符。
fn codepoints(root: &Path) -> Vec<u32> {
    let mut points = BTreeSet::new();
    for (start, end) in RANGES {
        points.extend(start..=end);
    }
    for high in 0xA1_u8..=0xF7 {
        for low in 0xA1_u8..=0xFE {
            let pair = [high, low];
            let (decoded, _, had_errors) = encoding_rs::GBK.decode(&pair);
            if !had_errors && let Some(ch) = decoded.chars().next() {
                points.insert(u32::from(ch));
            }
        }
    }
    for dir in ["crates", "docs", "specs"] {
        collect_repo_chars(&root.join(dir), &mut points);
    }
    points.into_iter().collect()
}

/// 递归读取仓库文本（只取 `.rs`／`.properties`／`.md`），忽略不可读与非 UTF-8 文件。
fn collect_repo_chars(dir: &Path, points: &mut BTreeSet<u32>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_repo_chars(&path, points);
            continue;
        }
        let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
        if !matches!(extension, "rs" | "properties" | "md") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        for ch in text.chars().filter(|ch| u32::from(*ch) > 0x7F) {
            points.insert(u32::from(ch));
        }
    }
}

fn display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).map_or_else(
        |_| path.display().to_string(),
        |rel| rel.display().to_string(),
    )
}
