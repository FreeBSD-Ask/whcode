# 原生预览依赖评估：PDF、Office 与 HTML

- **状态**：评估完成，待依赖引入批准
- **日期**：2026-12-23
- **检索日期**：2026-12-23（下文所有联网与注册表数据均取自该日）
- **关联**：ADR-138 草案（`docs/adr/ADR-138-adr-026-revision-embedded-browser-preview.md`）、
  ADR-026、ADR-027、ADR-040、ADR-131、NFR-212、NFR-215、FR-712
- **上游基线**：ZCode 4.2.0，commit `82a618d4`
- **范围**：`pdfrum` 0.6、`betteroffice-docx`／`betteroffice-xlsx`／`betteroffice-pptx` 0.7.1、
  `blitz` 0.3.0-beta.8 的只读评估。
- **非目标**：不修改 `Cargo.toml`、不写实现代码、不新增依赖、不修改 ADR 与矩阵、不构建候选依赖。

## 0. 方法、来源与检索日期

| 编号 | 来源 | 用途 | URL |
|---|---|---|---|
| S1 | crates.io 元数据，经 `cargo info` 读取 | 版本、许可证、`rust-version`、特性 | https://crates.io/crates/pdfrum ；https://crates.io/crates/betteroffice-docx ；https://crates.io/crates/betteroffice-xlsx ；https://crates.io/crates/betteroffice-pptx ；https://crates.io/crates/blitz ；https://crates.io/crates/betteroffice-fonts |
| S2 | docs.rs 文档 | API 与 crate 说明 | https://docs.rs/pdfrum/0.6.0 ；https://docs.rs/betteroffice-docx/0.7.1 ；https://docs.rs/betteroffice-xlsx/0.7.1 ；https://docs.rs/betteroffice-pptx/0.7.1 ；https://docs.rs/blitz/0.3.0-beta.8 |
| S3 | 上游仓库 | README、workspace 清单、构建策略 | https://github.com/PoHsuanLai/pdfrum ；https://github.com/openooxml/betteroffice ；https://github.com/DioxusLabs/blitz |
| S4 | BetterOffice 官方文档 | 字体包大小、渲染特性、用法 | https://docs.betteroffice.dev/docs/rust |
| S5 | 本机 cargo 注册表缓存中的发布包源码与各自 `Cargo.lock`（仓库外） | `build.rs`、`unsafe` 计数、`cargo tree --locked` 依赖解析 | 本地只读检查，2026-12-23 |
| S6 | 本仓现有约束 | 预算、平台、内存安全 | `docs/adr/ADR-027-native-gui-framework.md`、`specs/001-whcode-harness/spec.md`（NFR-212） |

方法说明：

- `cargo info <crate>` 只读 crates.io 元数据。该命令会把 crate 源码下载到用户 cargo 缓存
  （仓库外），不写仓库。
- 依赖树取自各发布包自带的 `Cargo.lock`，在缓存目录内执行
  `cargo tree --locked -e normal,build`（默认特性）。未执行 `cargo add`，未在仓库内产生文件。
- `unsafe` 计数是 `grep -rn "unsafe" --include="*.rs" <crate>/src | wc -l` 的表面计数，
  含注释与文档，不等于可靠性审计，也不区分 `unsafe` 块、`unsafe fn` 与 `unsafe impl`。
- 未做任何构建、链接或运行；所有目标三元组（`x86_64-pc-windows-gnullvm`）结果均为 `[待验证]`。

## 1. 结论摘要

| 候选 | 版本 | 许可证 | MSRV | C／C++ 或原生构建 | 自身 unsafe | iced 0.14 集成 | GPU 上下文 | 结论 |
|---|---|---|---|---|---|---|---|---|
| `pdfrum` | 0.6.0 | MIT OR Apache-2.0 | 1.92 | 默认特性下无 `cc`／`cmake`／`*-sys` | 默认树 16 个 crate 均 `#![forbid(unsafe_code)]` | 无 widget；`Pixmap` 经 iced `image` 显示 | 不需要（`vello-cpu`） | **可引入**（带条件） |
| `betteroffice-xlsx` | 0.7.1 | Apache-2.0 | 未声明 | `betteroffice-fonts` 用 `cc` 编译 C zstd 解码器 | facade 库代码无；测试模块有 `GlobalAlloc` | 无 widget；PNG 经 iced `image` | 不需要（`tiny-skia`） | **可作 Office 首个试点**（带条件） |
| `betteroffice-pptx` | 0.7.1 | Apache-2.0 | 未声明 | 同上 | facade 无 | 同上；另有显示列表 | 不需要 | **需条件**（Office 第二） |
| `betteroffice-docx` | 0.7.1 | Apache-2.0 | 未声明 | 同上，另含 `stacker`→`psm` 汇编 | facade 无 | 同上 | 不需要 | **需条件**（Office 第三） |
| `blitz` | 0.3.0-beta.8 | MIT OR Apache-2.0；Stylo 系 MPL-2.0 | 1.96.0 | 默认特性含 `aws-lc-sys`（C＋`cmake`）；关默认特性仍含 `wgpu`／`winit` | facade 0 处但无 `forbid`；依赖树大量 unsafe | 无 widget；自带 winit 外壳 | **facade 强制 GPU** | **不推荐**（HTML 暂缓） |

## 2. `pdfrum` 0.6.0

来源：S1、S2、S3、S5；仓库 https://github.com/PoHsuanLai/pdfrum ，文档
https://docs.rs/pdfrum/0.6.0 。

### 2.1 版本、许可证、MSRV

| 项 | 值 | 证据 |
|---|---|---|
| 当前版本 | 0.6.0（crates.io 最新，2026-12-23） | S1 |
| 许可证 | MIT OR Apache-2.0 | S1；发布包内含 `LICENSE-MIT`、`LICENSE-APACHE` |
| MSRV | 1.92（`rust-version`） | S1；workspace `Cargo.toml`（S3） |
| 本仓工具链对照 | 本仓 Rust 1.100.1，高于 1.92 | 本仓 `rust-toolchain.toml` |

### 2.2 依赖树与原生构建

默认特性为 `vello-cpu, edit, forms, codecs-all, system-fonts`（S1）。关键项（S5）：

- `vello_cpu` 0.2.0：默认 CPU 光栅器；
- `peniko` 0.6.1、`kurbo` 0.13.1：颜色与几何；
- `fontdb` 0.24.0（`system-fonts`）、`skrifa` 0.47.0、`read-fonts` 0.44.0：字体加载与解析；
- `miniz_oxide` 0.9 系、`hayro-ccitt` 0.3.0、`hayro-jbig2` 0.3.0、`hayro-jpeg2000` 0.4.0、
  `zune-jpeg` 0.5.15：压缩与图像编解码；
- `pdfrum-*` 内部子 crate。

对默认特性执行 `cargo tree --locked -e normal,build`：未出现 `cc`、`cmake`、`bindgen` 或
`*-sys` 原生构建项（S5）。README 的“no C/C++ in a library build”与该解析一致。GPU 后端
`pdfrum-raster-vello` 不在默认特性中（S1 特性表）。

### 2.3 unsafe 状况

- workspace 级 `[lints.rust] unsafe_code = "forbid"`（S3）。
- 默认依赖树中下载到的 16 个 `pdfrum-*` 发布 crate，其 `src/lib.rs` 全部含
  `#![forbid(unsafe_code)]`（S5，grep 实测）。README 称共 23 个 crate 发布；未进入默认树者
  未逐一核验 `[待验证]`，但受同一 workspace lint 约束。
- 唯一例外是 `pdfrum-capi`（C ABI，只在 `extern "C"` 内允许），不在依赖树中。
- `vello_cpu` 0.2.0 同样含 `#![forbid(unsafe_code)]`（S5）。
- 依赖树其余第三方 crate 未做完整审计 `[待验证]`。

### 2.4 与 iced 0.14 的集成

- **无 iced widget**。README 明言“Not a viewer: no window, caret, or widget chrome”，
  API 输出为 `Pixmap`（预乘 RGBA8）。
- 只能渲染到像素缓冲，再由 iced 显示。可行路径：
  `Pixmap` → `iced_core::image::Handle::from_rgba(width, height, pixels)` →
  `iced::widget::image`。`Handle::from_rgba` 在 iced 0.14.0 中存在（S5 源码核验）。
- 需要启用 iced 的 `image` 特性。本仓 `crates/whcode-gui/Cargo.toml` 当前未启用；
  `iced_tiny_skia` 0.14.1 在 `image` 特性下有 `Image::Raster` 绘制分支（S5 源码核验）。
- `Pixmap` 的通道序与 alpha 约定（预乘／直通）仍需在接入时验证 `[待验证]`。
- `vello-cpu` 为纯 Rust CPU 光栅，crate 说明称“no threads, no GPU handshake”；
  **不需要 GPU 上下文**，符合 NFR-212。

### 2.5 二进制体积与运行时内存

- 官方未给出二进制体积或运行时内存数据 `[待验证]`。
- 测量方法：
  1. 在仓库 release 配置下构建最小 iced 0.14 应用，分别在关闭／开启 `pdfrum` 时记录
     `whcode.exe` 大小，并用 `cargo bloat --release --crates` 归因；
  2. 用 `whcode-xtask measure-resources`（ADR-121）新增预览夹具：10 页 A4 PDF 在
     scale 1.0 与 2.0 各渲染一次，记录峰值 RSS、私有字节、线程、句柄与 CPU；
  3. 记录单页最大像素数与失败上限，确认渲染后内存可回落。

### 2.6 风险、回退与批次

- **风险**：0.x（预 1.0）API 变动；大页面或恶意 PDF 造成像素与内存峰值；字体回退与系统字体差异；
  `system-fonts` 会扫描系统字体；gnullvm 目标未实测。
- **缓解**：限制文件大小、页数、单页像素（宽×高上限）与渲染超时；在固定有界线程池的阻塞
  任务中渲染；一次只缓存一页；不使用 `system-fonts` 或显式登记字体。
- **回退**：系统默认应用打开（现行为）。
- **建议批次**：第一批（PDF 先）。

## 3. BetterOffice 三件套 0.7.1

来源：S1、S2、S3、S4、S5；仓库 https://github.com/openooxml/betteroffice ，文档
https://docs.betteroffice.dev/docs/rust 。

### 3.1 共同事实

| 项 | 值 | 证据 |
|---|---|---|
| 当前版本 | 三个 facade 均 0.7.1（crates.io 最新，2026-12-23） | S1 |
| 许可证 | facade 均 Apache-2.0；`betteroffice-fonts` 0.7.1 为 Apache-2.0 AND BSD-3-Clause | S1 |
| MSRV | crates.io 未声明 `rust-version`（“unknown”）；实际最低版本 `[待验证]` | S1 |
| 仓库工具链 | 1.100.1（`rust-toolchain.toml`），这是仓库固定值，不是 MSRV 声明 | S3 |

依赖树与原生构建：

- 三个 facade 都依赖 `betteroffice-fonts`。其 `build.rs` 在非 wasm 目标用 `cc` 编译
  vendored zstd 解码器 `vendor/zstd/zstddeclib.c`（zstd 1.5.7）到静态库（S5 源码实测）。
  上游 `THIRD-PARTY-NOTICES.md` 也写明它“compiled into the `betteroffice-fonts` crate for
  native targets”（S3）。
- `betteroffice-docx` 另依赖 `stacker` 0.1.25 → `psm` 0.1.32。`psm` 的 `build.rs` 在
  非 MSVC 的 `x86_64` Windows 目标上汇编 `src/arch/x86_64_windows_gnu.s`（S5）。
  这是汇编构建步骤，不是 C++，但不是纯 Rust。
- 其余关键项：`yrs` 0.27.4（CRDT 编辑核心）、`tiny-skia` 0.12.0（PNG 光栅）、
  `png` 0.18.1、`zune-jpeg` 0.5.15；docx 与 pptx 另含 `resvg`／`usvg` 0.48.1。
- 在 `x86_64-pc-windows-gnullvm` 上，`cc` 会走 llvm-mingw 的 clang 通道；能否顺利编译
  C 与汇编 `[待验证]`。该路径不引入 GNU 工具链源码，但要求 C 编译器可用。

unsafe 状况：

- 三个 facade 均未声明 `#![forbid(unsafe_code)]`。
- `betteroffice-docx`／`betteroffice-pptx` 的 `src` 无 `unsafe` 出现；
  `betteroffice-xlsx` 的 5 处全部位于 `#[cfg(test)] mod tests` 的 `GlobalAlloc`
  高水位测试分配器中（S5），不进入库构建。
- 依赖树含第三方 unsafe：`yrs` 73 处、`tiny-skia` 152 处（S5 表面计数，非审计）；
  `psm` 为汇编实现。完整审计 `[待验证]`。

iced 集成：

- 不提供 iced widget。输出为 PNG 字节（`render_png`，`tiny-skia` CPU 光栅）或显示列表
  （pptx 的 `render_slide`）。
- 集成路径：PNG → `iced::widget::image`（`Handle::from_bytes`，需 iced `image` 特性与
  PNG 解码），或先解码为 RGBA 再 `Handle::from_rgba`。**不需要 GPU 上下文**。

二进制体积与运行时内存：

- 官方数据：默认字体包 `fonts-latin` 4.6 MB、`fonts-intl` 2.2 MB、`fonts-cjk` 26.7 MB
  （S4）。默认特性三者全开，合计约 33.5 MB。可用
  `--no-default-features --features raster,fonts-latin` 裁剪（S4）。
- 二进制其余部分与运行时内存无官方数据 `[待验证]`；测量方法见 §5。

### 3.2 逐格式对照

| 项 | `betteroffice-docx` | `betteroffice-xlsx` | `betteroffice-pptx` |
|---|---|---|---|
| 版本／许可证 | 0.7.1／Apache-2.0 | 0.7.1／Apache-2.0 | 0.7.1／Apache-2.0 |
| 默认树关键项 | `yrs`、`tiny-skia`、`resvg`、`usvg`、`stacker`→`psm` | `yrs`、`tiny-skia`、`png`、`zune-jpeg` | `yrs`、`tiny-skia`、`resvg`、`usvg`、`png` |
| 原生构建 | C zstd 解码器＋`psm` 汇编 | C zstd 解码器 | C zstd 解码器 |
| facade 自身 unsafe | 0 | 仅 `#[cfg(test)]` | 0 |
| iced 集成 | PNG → `image` widget | PNG → `image` widget | 显示列表／PNG → `image` widget |
| 主要风险 | 依赖树最深、含汇编、CRDT | 大表与公式计算的内存峰值 | 媒体与 SVG 图片跳过、演示文稿体积 |
| 建议批次 | Office 第三 | Office 第一 | Office 第二 |

补充：

- **xlsx**：无 `psm`／`stacker`／`resvg`，默认树最轻，适合作 Office 试点。渲染入口包括
  `PngTarget::Range`、`Viewport` 与 `UsedRange`（S4）；大表应限制渲染范围。
- **pptx**：`render_slide` 返回显示列表，`render_png` 产出 PNG（S4）。官方说明 SVG 图片只画路径与基本形状，
  文本与内嵌位图留空，跳过项计入 `skipped_images`（S4）——预览必须显示诊断，不能把跳过当成功。
- **docx**：能力最全但依赖最重，且引入 `psm` 汇编；放在 Office 批次末尾。
- **回退（三者相同）**：系统默认应用打开（现行为）。未知格式或超限文件直接回退。

## 4. `blitz` 0.3.0-beta.8

来源：S1、S2、S3、S5、S6；仓库 https://github.com/DioxusLabs/blitz ，文档
https://docs.rs/blitz/0.3.0-beta.8 。

### 4.1 版本、许可证、MSRV

| 项 | 值 | 证据 |
|---|---|---|
| 当前版本 | 0.3.0-beta.8（crates.io 最新，2026-12-23） | S1 |
| 许可证 | MIT OR Apache-2.0；Stylo 系为 MPL-2.0 | S1；`stylo`、`stylo_atoms`、`stylo_dom` 的 `Cargo.toml` 均为 MPL-2.0（S5） |
| MSRV | 1.96.0（`rust-version`） | S1 |
| 状态 | beta，上游 README 称“still many bugs and missing features” | S3 |

### 4.2 依赖树与原生构建

- facade 直接依赖 `anyrender_vello` 0.17.0（GPU 渲染，`wgpu` 30.0.2、`vello` 0.12.1）、
  `blitz-shell`（含 `winit` 0.31.0-beta.5）、`blitz-dom`（`stylo` 0.26.0、`taffy` 0.17.0、
  `parley` 0.14.0）、`blitz-paint`、`blitz-html`（S5）。
- 默认特性含 `net`：`reqwest` 0.13.5 → `rustls` 0.23.48 → `aws-lc-sys` 0.47.0，
  后者用 `cc` 与 `cmake` 构建 C 代码（S5）。
- 即使 `--no-default-features`，`anyrender_vello`（含 `wgpu`）与 `winit` 仍在树中
  （S5 实测）。即 facade 无法摆脱 GPU 上下文与 winit。
- `Cargo.lock` 共 491 个包条目（含全特性与全平台解析，S5）。

### 4.3 unsafe 状况

- facade 自身 `src` 无 `unsafe` 出现，但未声明 `#![forbid(unsafe_code)]`（S5）。
- 依赖树表面计数（S5，含注释，非审计）：`winit-win32` 0.31.0-beta.5 为 621 处、
  `wgpu-core` 30.0.2 为 582 处、`stylo_*` 为 3 处。完整审计 `[待验证]`。
- 结论：`blitz` 的“零 unsafe”只成立于 facade 表面，不成立于整棵依赖树。

### 4.4 与 iced 0.14 的集成

- **无 iced widget**。`blitz` 自带 `blitz-shell` 与 winit 事件循环；`blitz` 0.3.0-beta.8
  的 facade 直接使用 `anyrender_vello::VelloWindowRenderer`（GPU）与 `winit`。
- **winit 版本冲突**：本仓经 `iced_winit` 0.14.1 使用 `winit` 0.30.13（本仓 `Cargo.lock`），
  Blitz 使用 0.31.0-beta.5。两套事件循环不能在同一线程共存，必须绕过 `blitz-shell`。
- **GPU 上下文**：facade 强制创建 `wgpu` 渲染器，与 NFR-212“默认不创建 GPU 上下文”直接冲突。
- 纯 CPU 离屏路径只在低层组合中存在：`blitz-dom` ＋ `blitz-html` ＋ `blitz-paint` ＋
  `anyrender_vello_cpu`（上游 `examples/screenshot.rs` 即此组合，S3）。这不是 `blitz`
  facade 的受支持 API，且需自行接 iced `image`。
- 仓库铁律 ADR-026 的“原生 GUI”解释：Blitz 是 HTML 渲染引擎，不是 WebView；但它仍带来
  独立的事件循环与 GPU 渲染栈，集成成本不低于 WebView。

### 4.5 二进制体积与运行时内存

- 官方无体积或内存数据 `[待验证]`。
- 测量方法：构建最小 iced＋`blitz` facade 与 iced＋低层 CPU 组合两个探针，记录 exe 大小、
  空闲与渲染后的 RSS／私有字节／线程／句柄；用 `measure-resources` 夹具渲染 200 KB 静态 HTML，
  记录创建 wgpu 上下文前后的线程与句柄增量。GPU 上下文一旦创建，按 NFR-212 即需单独批准。

### 4.6 风险、回退与批次

- **风险**：GPU 上下文与线程／句柄预算（ADR-027 余量只有 2 线程、11 句柄）；winit 双版本；
  Stylo 系 MPL-2.0 的分发义务；beta API；默认 `net` 引入 C 构建与网络面；依赖树 491 个包。
- **缓解（若用户坚持 HTML）**：只用低层 CPU 组合（`blitz-dom`／`blitz-html`／`blitz-paint`／
  `anyrender_vello_cpu`），禁用 `net`，只渲染工作区内单文件，限制像素与超时，单列预算。
- **回退**：系统浏览器或默认应用打开。
- **建议批次**：第三批（HTML 最后）；v1 不推荐。

## 5. 与资源预算、NFR-212 和许可证的对照

资源预算（ADR-027，S6）：空闲 1200×800 下 RSS ≤ 96 MB、私有 ≤ 80 MB、线程 ≤ 24、
句柄 ≤ 256、CPU ≤ 0.2% 单核。ADR-027 修订记录的最近实测为 RSS 81.3 MB、私有 45.8 MB、
线程 22、句柄 245、CPU 0.0%（2026-11-22）。据此余量约为 RSS 14.7 MB、私有 34.2 MB、
线程 2、句柄 11。

- **`pdfrum`／BetterOffice**：CPU 光栅，无自有常驻线程（`vello_cpu` 说明称无线程；
  `tiny-skia` 为单线程），不建 GPU 上下文。主要压力是渲染瞬间的内存峰值，必须在有界线程池
  的阻塞任务中执行并设像素上限。是否能在余量内完成 `[待验证]`。
- **`blitz`**：`wgpu` 与 `winit` 会创建线程、句柄与 GPU 上下文，从结构上冲击上述余量，
  并违反 NFR-212 的默认值。是否超标需实测，但“需要 GPU 上下文”已是确定事实。

许可证：

- `pdfrum`：MIT／Apache-2.0；BetterOffice：Apache-2.0，字体包另有 BSD-3-Clause；
  `blitz`：MIT／Apache-2.0，但 Stylo 系为 MPL-2.0。
- MPL-2.0 是文件级弱 copyleft，分发时需满足对应文件源码可得等义务。本仓已有 MPL-2.0
  资产（Mozilla CA 包，ADR-040），但依赖级登记与合规结论 `[待验证]`，不得默认无义务。

## 6. 建议批次与引入条件

| 批次 | 格式 | 依赖 | 前置条件 | 启动判据 |
|---|---|---|---|---|
| P1 | PDF | `pdfrum` 0.6.0，最小特性（`vello-cpu`＋所需 codecs，不用 `system-fonts`） | ADR-138 正式批准；gnullvm 构建通过；像素／超时上限；iced `image` 特性 | 单页预览在预算内，失败回退系统应用 |
| P2 | Office | 先 `betteroffice-xlsx`，再 `betteroffice-pptx`，最后 `betteroffice-docx` | 接受 C zstd 构建；裁剪字体包（至少关闭 `fonts-cjk`）；每格式独立开关 | 每格式单独测量，不达标即停在该格式 |
| P3 | HTML | `blitz`（或低层 CPU 组合） | 用户批准 GPU 例外或 CPU 组合方案；MPL 登记；winit 冲突解决；预算单列 | v1 不启动 |

所有批次共同条件：

1. 用户与 ADR-138 对每个依赖的正式批准；
2. `x86_64-pc-windows-gnullvm` 构建与运行验证（含 `psm` 汇编与 zstd C）；
3. ADR-027 总预算内实测，或用户批准单列预览预算；
4. 许可证登记（MPL-2.0、BSD-3-Clause、zstd）；
5. 安全上限（文件大小、页数、像素、超时）与失败隔离；
6. 每格式功能开关，关闭后不残留线程、句柄或缓存。

## 7. 未取得项

以下项目在本评估中未取得证据，均标 `[待验证]`：

- BetterOffice 的实际 MSRV（crates.io 未声明，仓库只固定 1.100.1）。
- 三个候选依赖树的完整 `unsafe` 审计（本文件只有表面计数）。
- 三者的二进制体积增量与运行时峰值内存、线程、句柄实测。
- `x86_64-pc-windows-gnullvm` 上的实际构建结果（尤其 `psm` 汇编、zstd C 与 `vello_cpu` SIMD）。
- iced 0.14 `image` widget 在 `iced_tiny_skia` 下的实际渲染结果与预乘 alpha 约定。
- Blitz 低层 CPU 离屏组合的稳定 API、资源占用与安全边界。
- Stylo 系 MPL-2.0 依赖的许可证登记与分发义务结论。
- 三者的官方性能与内存数据（上游均未提供）。
