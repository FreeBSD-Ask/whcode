//! 品牌图标派生（T457／FR-828，迁移自 `.github/scripts/make-brand-assets.py`）。
//!
//! `assets/brand/logo.svg` 是唯一母版；本模块从母版派生两种入库产物：
//!
//! | 产物 | 消费方 | 形态 |
//! |---|---|---|
//! | `crates/whcode-gui/assets/brand/icon-64.rgba` | GUI 窗口图标 | 64×64 原始 RGBA |
//! | `crates/whcode-web/frontend/favicon.ico` | Web `/favicon.ico` | 16/32/48 三帧 ICO |
//!
//! 母版是“位图封装”：`<defs>` 里的 `<image id="imgN">` 内嵌 base64 PNG，两个 `<use>`
//! 按 x／y 偏移叠合。派生在构建前一次完成、产物入库；运行期只 `include_bytes!`。
//!
//! 确定性：PNG 解码、合成、缩放与 ICO 编码全部由固定版本 crate 完成，不写时间戳。

use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// 母版画布尺寸（viewBox 与 `<image>` 尺寸均为 1080×1080）。
const CANVAS: u32 = 1080;
/// GUI 窗口图标边长。
const GUI_ICON_SIZE: u32 = 64;
/// favicon 三帧尺寸（与母版派生约定一致）。
const FAVICON_SIZES: [u32; 3] = [16, 32, 48];

/// 一条 `<use>`：层 id 与偏移。
struct LayerUse {
    id: String,
    x: i64,
    y: i64,
}

/// `brand-assets` 子命令入口。
///
/// # Errors
///
/// 母版缺失、结构不符、base64／PNG 解码失败、产物写入失败或 `--check` 发现漂移时
/// 返回错误文本；调用方以非零退出码结束。
pub(crate) fn run(root: &Path, args: &[String]) -> Result<i32, String> {
    let mut check = false;
    for arg in args {
        match arg.as_str() {
            "--check" => check = true,
            other => return Err(format!("未知参数：{other}（可用：--check）")),
        }
    }

    let master = root.join("assets/brand/logo.svg");
    let gui_icon = root.join("crates/whcode-gui/assets/brand/icon-64.rgba");
    let favicon = root.join("crates/whcode-web/frontend/favicon.ico");
    let bytes = derive(&master)?;
    let outputs = [(gui_icon, bytes.gui_icon), (favicon, bytes.favicon)];

    if check {
        let mut drifted = Vec::new();
        for (path, expected) in &outputs {
            match std::fs::read(path) {
                Ok(actual) if actual == *expected => {}
                Ok(_) => drifted.push(format!("{}：与母版派生结果不一致", display(root, path))),
                Err(_) => drifted.push(format!("{}：缺失", display(root, path))),
            }
        }
        if drifted.is_empty() {
            println!("品牌图标产物一致（{} 个）", outputs.len());
            return Ok(0);
        }
        println!("品牌图标产物与母版漂移：");
        for line in &drifted {
            println!("  - {line}");
        }
        println!("修复：cargo run -p whcode-dev --bin whcode-xtask -- brand-assets");
        return Ok(1);
    }

    for (path, data) in &outputs {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("创建目录 {} 失败：{err}", parent.display()))?;
        }
        std::fs::write(path, data).map_err(|err| format!("写入 {} 失败：{err}", path.display()))?;
        println!("写出 {}（{} 字节）", display(root, path), data.len());
    }
    Ok(0)
}

/// 派生后的两种产物字节。
struct Derived {
    gui_icon: Vec<u8>,
    favicon: Vec<u8>,
}

fn derive(master: &Path) -> Result<Derived, String> {
    let svg = std::fs::read_to_string(master)
        .map_err(|err| format!("母版缺失或不可读：{}（{err}）", master.display()))?;
    let document = roxmltree::Document::parse(&svg)
        .map_err(|err| format!("母版不是合法 XML：{}（{err}）", master.display()))?;

    let mut layers: Vec<(String, String)> = Vec::new();
    let mut uses: Vec<LayerUse> = Vec::new();
    for node in document.root_element().descendants() {
        if !node.is_element() {
            continue;
        }
        let href = node
            .attributes()
            .find(|attr| attr.name() == "href")
            .map(|attr| attr.value().to_string())
            .unwrap_or_default();
        match node.tag_name().name() {
            "image" => {
                let id = node.attribute("id").unwrap_or_default();
                if let Some(payload) = href.strip_prefix("data:image/png;base64,")
                    && id.starts_with("img")
                    && id[3..].chars().all(|c| c.is_ascii_digit())
                    && !id[3..].is_empty()
                {
                    layers.push((id.to_string(), payload.to_string()));
                }
            }
            "use" => {
                if let Some(id) = href.strip_prefix('#')
                    && id.starts_with("img")
                    && id[3..].chars().all(|c| c.is_ascii_digit())
                    && !id[3..].is_empty()
                {
                    let x = node.attribute("x").unwrap_or("0").parse().unwrap_or(0);
                    let y = node.attribute("y").unwrap_or("0").parse().unwrap_or(0);
                    uses.push(LayerUse {
                        id: id.to_string(),
                        x,
                        y,
                    });
                }
            }
            _ => {}
        }
    }

    if layers.is_empty() || uses.is_empty() {
        return Err(
            "母版结构不符合预期：需要 <image id=\"imgN\" href=\"data:image/png;base64,…\"> \
             与 <use href=\"#imgN\" x=… y=…>；不得回退到只取第一层"
                .to_string(),
        );
    }
    for entry in &uses {
        if !layers.iter().any(|(id, _)| id == &entry.id) {
            return Err(format!("母版 <use> 引用了不存在的层：{}", entry.id));
        }
    }

    let mut canvas = image::RgbaImage::from_pixel(CANVAS, CANVAS, image::Rgba([0, 0, 0, 0]));
    for entry in &uses {
        let payload = layers
            .iter()
            .find(|(id, _)| id == &entry.id)
            .map(|(_, payload)| payload.as_str())
            .ok_or_else(|| format!("母版层缺失：{}", entry.id))?;
        let png = STANDARD
            .decode(payload)
            .map_err(|err| format!("层 {} 的 base64 解码失败：{err}", entry.id))?;
        let layer = image::load_from_memory(&png)
            .map_err(|err| format!("层 {} 的 PNG 解码失败：{err}", entry.id))?
            .to_rgba8();
        let x = u32::try_from(entry.x).unwrap_or(0);
        let y = u32::try_from(entry.y).unwrap_or(0);
        image::imageops::overlay(&mut canvas, &layer, i64::from(x), i64::from(y));
    }

    let icon = image::imageops::resize(
        &canvas,
        GUI_ICON_SIZE,
        GUI_ICON_SIZE,
        image::imageops::FilterType::CatmullRom,
    );
    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in FAVICON_SIZES {
        let frame =
            image::imageops::resize(&canvas, size, size, image::imageops::FilterType::CatmullRom);
        let encoded = ico::IconDirEntry::encode(&ico::IconImage::from_rgba_data(
            size,
            size,
            frame.into_raw(),
        ))
        .map_err(|err| format!("{size}×{size} ICO 帧编码失败：{err}"))?;
        icon_dir.add_entry(encoded);
    }
    let mut favicon = Vec::new();
    {
        let cursor = std::io::Cursor::new(&mut favicon);
        icon_dir
            .write(cursor)
            .map_err(|err| format!("ICO 写出失败：{err}"))?;
    }

    Ok(Derived {
        gui_icon: icon.into_raw(),
        favicon,
    })
}

fn display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).map_or_else(
        |_| path.display().to_string(),
        |rel| rel.display().to_string(),
    )
}
