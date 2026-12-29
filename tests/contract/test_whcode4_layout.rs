//! GUI／TUI 会话区布局结构契约（T441／FR-812／ADR-105）。
//!
//! 只校验“布局骨架存在且方向正确”：GUI 用 stack 把 composer 覆盖在会话区底部、
//! 正文预留 dock 高度；TUI 的转写区在上、composer 行在下；GUI 不引入浏览器套壳。
//! 视觉、按键与资源仍由 GUI 冒烟与探针承担，本测试不替代它们。

use std::path::PathBuf;

fn repo_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(rel)
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(repo_path(rel)).unwrap_or_else(|err| panic!("{rel}: {err}"))
}

/// GUI 源文件全部拼接（005 REC-013 拆分为多模块后，布局锚点须跨模块查找）。
fn read_gui_sources() -> String {
    let dir = repo_path("crates/whcode-gui/src");
    let mut names: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("读取 {} 失败：{err}", dir.display()))
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .collect();
    names.sort();
    let mut out = String::new();
    for path in names {
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        out.push_str(&text);
        out.push('\n');
    }
    out
}

#[test]
fn gui_docks_composer_inside_chat_viewport() {
    let source = read_gui_sources();
    for needle in [
        "const CHAT_DOCK_RESERVE: f32",
        "Padding::default().bottom(CHAT_DOCK_RESERVE)",
        "stack(vec![",
        "align_y(iced::Alignment::End)",
    ] {
        assert!(source.contains(needle), "GUI 缺少布局锚点：{needle}");
    }
    let conversation = source
        .find("scrollable(\n            container(column(body))")
        .expect("GUI 会话滚动区必须包住正文容器");
    let dock = source
        .find("let docked: Element")
        .expect("GUI 必须有 dock 层");
    assert!(conversation < dock, "正文滚动区必须在 dock 之前");
}

#[test]
fn tui_keeps_transcript_above_composer() {
    let source = read("crates/whcode-tui/src/lib.rs");
    let content = source
        .find("draw_content(frame, rows[1]")
        .expect("TUI 必须绘制中部内容区");
    let composer = source
        .find("if composer_height == 1")
        .expect("TUI 必须有 composer 行");
    let slash_row = source
        .find("frame.render_widget(Paragraph::new(lines).style(base), rows[2])")
        .expect("TUI 必须绘制 `/` 候选面板行（Composer 上方，z.M.083）");
    let composer_row = source
        .find("frame.render_widget(Paragraph::new(Line::from(composer)).style(base), rows[3])")
        .expect("TUI composer 必须占独立行");
    assert!(
        content < composer && composer < composer_row,
        "TUI 行序必须是内容区、composer、状态"
    );
    assert!(
        slash_row < composer_row,
        "TUI `/` 候选面板行必须在 composer 之上"
    );
    assert!(
        source.contains("if view == ViewId::Chat"),
        "TUI 必须有 Chat 视图转写分支"
    );
}

#[test]
fn gui_has_no_browser_shell_dependency() {
    let manifest = read("crates/whcode-gui/Cargo.toml");
    for forbidden in ["tauri", "wry", "webview", "electron", "cef"] {
        assert!(
            !manifest.to_ascii_lowercase().contains(forbidden),
            "GUI 不得引入浏览器套壳依赖：{forbidden}"
        );
    }
}
