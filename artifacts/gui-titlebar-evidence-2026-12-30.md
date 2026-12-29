# GUI 主视图窗控与窗口拖动修复证据（z.M.074／ADR-146，2026-12-30）

- **日期**：2026-12-30
- **范围**：z.M.074／FR-814／T443／Check 515；ADR-146 D1—D4 修订；用户真机报告
  “Windows 默认 GUI 右上角没有最小化／最大化／关闭按钮，且窗口无法移动”。
- **结论**：缺陷已定位并修复；本地单测与真机截图、拖动、最大化／还原、最小化／还原、
  主菜单、关闭路径均已取得样本；状态行拖动与关闭按钮点击的真机样本**未取得**（见 §4）。

## 1. 根因

1. 自绘窗控三按钮只挂在 `panels::main_view_header`（自动化／插件市场辅助主视图）与
   `panels::draft_drag_bar`（草稿态），对话页主视图 `view` 的 `header` 按钮区只有主菜单
   按钮，没有三按钮；Windows 窗口为无边框（`decorations: false`），主视图因此完全没有
   最小化／最大化／关闭入口。
2. 拖动区只包标题文字列（`title_col`）：工作区状态行（路径／分支／计数行）与窗口顶缘
   24px 留白（外层容器 8px＋内容面板上内边距 16px）不参与拖动，用户按在顶栏或窗口顶缘
   拖动时窗口不动。
3. `update` 的 turn 运行期冻结门只放行 `Resized`／`WindowMaximized`，未放行
   `WindowDrag`／`WindowResizeStart`／`WindowResizeEnd`／`WindowSystemMenu`／
   `WindowMinimize`／`WindowToggleMaximize`／`WindowControlsClose`／`WindowClose`，
   turn 运行中窗口拖不动、最小化／最大化／关闭无响应。
4. 真机复现主菜单打开时暴露既有缺陷：`ResizeHandle` 声明了 `state()` 却未覆写 `tag()`，
   树标签为“无状态”；主菜单覆盖层包住整壳后按位对齐把分隔条节点复用给无状态控件，
   `update` 对 `FocusState` 的 downcast 触发 `Downcast on stateless state` panic。

## 2. 改动

| 文件 | 改动 |
|---|---|
| `crates/whcode-gui/src/panels.rs` | 新增 `window_control_buttons`（三按钮统一入口，主视图／辅助主视图／草稿态共用）与 `window_drag_strip`／`TOP_DRAG_STRIP_HEIGHT`（顶缘 24px 拖动带）；辅助主视图与草稿态改用共用入口 |
| `crates/whcode-gui/src/view.rs` | 主视图按钮区追加三按钮；工作区状态行＋标题行整栏包入 `MouseArea`（按钮先捕获）；`base` 叠层加入顶缘拖动带（位于 `resize_bands` 之下） |
| `crates/whcode-gui/src/update.rs` | 冻结门放行窗口拖动／缩放／系统菜单／窗控／关闭；窗口动作抽成 `window_*_task` 唯一入口；运行期关闭不写草稿 |
| `crates/whcode-gui/src/resize.rs` | `ResizeHandle` 补 `tag() -> Tag::of::<FocusState>()` |
| `crates/whcode-gui/src/events.rs` | 主菜单段注释更正为无边框自绘窗控现状 |
| `crates/whcode-gui/src/tests/titlebar.rs` | 新增 `main_view_renders_window_controls_and_drag_strip`、`turn_running_keeps_window_actions_reachable` |
| `docs/adr/ADR-146-*.md` | 修订记录（2026-12-30） |
| `docs/matrices/ui-surface-registry.toml`／`zcode4-ui-parity.md` | z.M.074 锚点同步（`ui-matrix generate --apply`） |
| `CHANGELOG.md` | `[Unreleased]` 条目 |

## 3. 已取得的证据

### 3.1 本地门禁

| 项 | 命令 | 结果 |
|---|---|---|
| GUI 单测 | `cargo test -p whcode-gui --locked` | 170 passed；0 failed |
| 格式 | `cargo fmt --all --check` | 通过 |
| 文风／换行 | `whcode-xtask docs-style`／`eol` | 无违规／0 违规 |
| 对等矩阵 | `whcode-xtask ui-matrix check` | surfaces=149 capabilities=91 licenses=26 |

### 3.2 真机（Windows 11 build 26300，26H2，DPI 200%，屏幕 2308×1080）

- 构建：`cargo build -p whcode-bin --locked`（调试版，2026-12-30 00:27 构建）。
- 启动：`whcode.exe --gui --workspace <临时目录>`。默认入口（无 `--gui`）在无交互控制台
  时按既有设计打印提示并退出 0（CI 保护）；Windows 交互控制台默认 GUI 由
  `default_entry(true) == EntrySelector::Gui` 单测与 `crates/whcode-bin/src/main.rs`
  的 `launch_selected_entry` 路径保证，本次未改动。
- 窗口：默认 1200×800 逻辑像素在 200% DPI 下为 2400×1600 物理像素，超出本机屏幕；
  验证时用 `SetWindowPos` 调整为 2200×1000 物理像素并归位 (0,0)。

| 检查项 | 操作 | 观察 |
|---|---|---|
| 主视图窗控渲染 | 截图 `artifacts/gui-titlebar-main-2026-12-30.png`、裁剪 `…-topright-2026-12-30.png` | 标题行右端依次为 `Menu`、`–`（最小化）、`□`（最大化）、`×`（关闭） |
| 标题行拖动 | 在 (600,140) 按下，移动 (+60,+40) | 窗口 rect (0,0,2200,1000) → (60,40,2260,1040)，位移 (60,40) |
| 顶缘拖动带拖动 | 在 (1000,20) 按下，移动 (+40,+20) | 位移 (40,20) |
| 主菜单 | 点击 `Menu` | 覆盖层打开（截图 `artifacts/gui-titlebar-caption-menu-2026-12-30.png`），进程存活、无 panic；点击背景关闭，进程存活 |
| 最大化 | 点击 `□` | rect (-13,-13,2321,997)（Windows 最大化外框）；截图 `artifacts/gui-titlebar-maximized-2026-12-30.png`、`…-topright-2026-12-30.png`；`SW_RESTORE` 后回到 (0,0,2200,1000) |
| 最小化 | 点击 `–` | `IsIconic` 为真；`SW_RESTORE` 后回到 (0,0,2200,1000) |
| 关闭路径 | `PostMessage(WM_CLOSE)` | 窗口销毁、进程退出码 0（`CloseRequested` → `WindowClose` → 保存草稿 → 关闭） |

## 4. 未取得的证据（缺口登记）

1. **Windows 10 与 Snap／全屏组合**：本机只有 Windows 11；沿用 ADR-146 已知限制 1、6。
2. §3.2 记录的三项缺口（状态行拖动、关闭按钮点击、窗控未贴窗口外沿）已在同日第二轮修订中
   补齐，见 §5；§3.2 与 `…-main-2026-12-30.png` 保留为修订前基线，不作为最终形态。

## 5. 窗控贴边修订（同日第二轮，用户指出“按钮位置错误，应该靠最上边”）

### 5.1 改动

- `panels::window_caption_bar` 与 `CAPTION_BUTTON_WIDTH`（46）／`CAPTION_BUTTON_HEIGHT`（32）：
  主菜单＋最小化／最大化／关闭四枚按钮共宽 190 逻辑像素，紧贴窗口上缘与右缘（0 内边距），
  顺序仍为“主菜单在自绘窗控左侧”；`caption_menu_button` 与 `window_control_buttons` 统一
  46×32 列宽与居中字形。
- `view` 内容面板上内边距由 `SP_4`（16）改 `SP_5`（24），与外层 `SP_2`（8）合计 32，
  等于贴边窗控条高度：窗控条正好落在顶缘留白带内，不压住工作区状态行、标题行或
  自动化／草稿态顶栏；主视图、辅助主视图、草稿态统一不再内联窗控（macOS 系统窗控下仍保留
  顶栏主菜单入口）。
- `TOP_DRAG_STRIP_HEIGHT` 同步为 32（仍覆盖顶缘留白）；`resize_bands` 顶边缩放带让出
  右上角 190×6 区域（不画东北角带），右边缩放带从窗控条下方开始，避免抢按钮点击。

### 5.2 真机证据（Windows 11 build 26300，DPI 200%，前台窗口有效）

窗口归位 (0,0,1200,800) 物理像素（600×400 逻辑像素）；窗控条物理高度 64、单按钮宽 92。
从右向左按钮中心：关闭 (1154,32)、最大化 (1058,32)、最小化 (962,32)、菜单 (866,32)。

| 检查项 | 操作 | 观察 |
|---|---|---|
| 贴边渲染 | 截图 `artifacts/gui-titlebar-edge-2026-12-30.png`、裁剪 `…-topright-2026-12-30.png` | 四枚按钮紧贴窗口右上角上缘与右缘，工作区状态行在其下方，无重叠 |
| 最大化／还原 | 点击 (1058,32) 两次 | rect (0,0,1200,800) → (-13,-13,2321,997) → (0,0,1200,800)；截图 `…-edge-maximized-2026-12-30.png` |
| 主菜单 | 点击 (866,32) | 覆盖层打开、进程存活无 panic；截图 `…-edge-menu-2026-12-30.png`；点背景关闭存活 |
| 顶缘拖动 | (400,20) 移动 (+40,+20) | 位移 (40,20) |
| 标题行拖动 | (650,160) 与 (650,120) 移动 (+40,+20) | 均位移 (40,20)（含状态行与标题行） |
| 最小化 | 点击 (962,32) | `IsIconic` 为真；`SW_RESTORE` 后回到 (0,0,1200,800) |
| 关闭按钮 | 点击 (1154,32) | 窗口销毁、进程退出 |

本地门禁复核：`cargo test -p whcode-gui --locked` 170 passed；
`cargo clippy -p whcode-gui --all-targets --locked -- -D warnings` 零告警；
`cargo fmt -p whcode-gui --check` 通过；`docs-style`／`eol`／`ui-matrix check` 通过。
