# 本机 HTML 预览边界（WHCode 适配，FR-843／T473）

- **状态**：边界登记（2026-12-14）。HTML 在 WHCode 中按**文本源码**预览，不渲染、不内嵌
  浏览器引擎；Chrome 扩展 backend 登记不排期（需设备浏览器 ADR，ADR-112 默认不含设备控制）。
- **上游依据**：ZCode `82a618d4` 的 `docs/browser-use/local-html-preview.md` 与
  `2026-11-18-chrome-extension-backend-spec.md`。本文件只登记 WHCode 的落点与差异。

## 1. 本机 HTML 预览

- `whcode_app::preview::preview_workspace_file` 把 `.html`／`.htm` 归为 `PreviewKind::Text`：
  返回有界 UTF-8 源码，绝不交给任何渲染器或浏览器引擎。
- 路径口径：只接受工作区相对路径；拒绝绝对路径、`..`、根与盘符前缀；`canonicalize` 后
  必须仍以工作区根为前缀（符号链接逃逸同样拒绝）。
- 大小上限：单次读取 ≤ 256 KiB（`PREVIEW_HARD_CAP_BYTES`），超出截断并在结果中标记。
- 非文本内容（NUL、非 UTF-8）显式拒绝，不伪造空内容。
- 桌面 GUI 不内嵌 WebView（ADR-026）；HTML 的图形化查看交给系统默认应用，与其它白名单
  类型同一路径。

## 2. 浏览器扩展 backend

未实现，登记不排期：加载浏览器扩展需要设备浏览器 backend 的 ADR 与授权／签名校验模型，
当前平台边界不含设备控制（ADR-112）。WHCode 不提供可加载的扩展运行期，也不开放相关端口。

## 3. 证据

- `preview::tests::html_previews_as_source_text_without_rendering`：HTML 返回文本源码而非
  渲染结果。
- `preview::tests::preview_reads_text_within_cap_and_rejects_bad_paths`：越界、缺失与非白名单
  类型拒绝。
- `preview::tests::preview_text_truncates_at_cap`：大小上限与截断标记。
- 依赖核对：`whcode-gui` 依赖中无 WebView／CEF／Tauri／Electron（ADR-026 由依赖与预算门禁
  共同约束）。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| HTML 仍按文本预览 | `git grep -n 'html' crates/whcode-app/src/preview.rs` | 出现渲染路径即复审 |
| 无浏览器引擎依赖 | `git grep -n 'webview\|cef\|tauri\|electron' crates/*/Cargo.toml` | 有命中即违反 ADR-026，复审 |
| 路径边界仍在 | `git grep -n 'resolve_within' crates/whcode-app/src/preview.rs` | 消失即复审 |
