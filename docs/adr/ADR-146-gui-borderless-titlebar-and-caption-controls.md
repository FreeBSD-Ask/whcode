# ADR-146：GUI 无边框自绘标题栏与窗控（z.M.074）

- **状态**：已批准（2026-12-29 用户 AskUserQuestion 决策：z.M.074 先出 ADR 再实现）
- **日期**：2026-12-29
- **关联**：FR-814／T443／Check 515（z.M.074）；ADR-026（GUI 必须原生渲染）、ADR-027（iced＋tiny-skia 选型与资源预算）、ADR-106（并发优先，窗口动作仍走有界单帧）、`docs/matrices/zcode4-ui-parity.md` z.M.074
- **上游依据**：ZCode `4.2.0`（commit `82a618d4`）的 `docs/ui/windows-titlebar-menu.md`、`docs/ui/windows-caption-menu-button.md`（`local/zcode-src` 只读快照，不入库、不入 `crates/`）；`iced` `0.14`（`window::drag_resize`／`show_system_menu`／`is_maximized`／`resize_events`、Windows `PlatformSpecific` 的 `undecorated_shadow`／`corner_preference`）

## 1. 背景与矛盾

上游 4.2.0 在 Windows／Linux 桌面端要求：主窗口改为无边框自绘标题栏，右上角保留系统窗口控制（最小化／最大化／关闭），自绘“菜单”按钮紧贴原生窗控左侧；工作区外沿样式随 Windows 10／11 与最大化状态变化（Win11 普通窗口保持 DWM 圆角与完整弱边框，最大化时内容面板四角转直角，Win10 保持既有外圆角）；标题栏区域参与主内容布局并提供拖拽区。

本仓 `whcode-gui` 当前使用 iced 原生窗口（`window::Settings::default()`，`decorations` 默认开），`main_chrome` 为 `WindowControls::System`；顶栏已具备 `Inline`（自绘窗控）布局与消息路径（`WindowDrag`／`WindowMinimize`／`WindowToggleMaximize`／`WindowControlsClose`），但未在无边框窗口下启用；`whcode_platform::window::window_controls_style()` 已声明“非 macOS 为自绘”，装配却注入 `System`。z.M.074 因此判为 `部分`：无边框自绘标题栏、系统菜单按钮贴原生窗控、DWM 圆角状态未做。

矛盾：上游要求桌面窗口外观由 Windows／DWM 与系统窗控决定，而本仓必须保持原生渲染（ADR-026）、零 `unsafe`、前端预算（ADR-027：空闲 1200×800 下 RSS ≤ 96 MB、线程 ≤ 24、句柄 ≤ 256、CPU ≤ 0.2% 单核）、平台差异收敛于 `whcode-platform`（NFR-101），且不得用交叉编译或本地推断冒充平台结论。

## 2. 决策

### D1 无边框窗口与自绘窗控

`whcode-gui` 启动时读取 `whcode_platform::window::window_controls_style()`：

- `System`（macOS）：保持 `window::Settings` 默认（系统装饰），`main_chrome = System`，不画自绘窗控；
- `Inline`（Windows／Linux）：`window::Settings { decorations: false, resizable: true, closeable: true, minimizable: true, platform_specific: { drag_and_drop: true, skip_taskbar: false, undecorated_shadow: true, corner_preference: Round }, .. }`（Windows 平台段；Linux 仅 `decorations: false` 与阴影/拖拽默认），`main_chrome = Inline`。

自绘窗控沿用 `main_view_header` 现有三按钮与消息（`–`／`□`／`×`），尺寸与 `FONT_CAPTION` 命中区对齐上游列宽口径（按钮宽约 32 px＋菜单按钮约 32 px，`header_layout` 保证按钮区不进入拖拽区与左侧安全区）。

### D2 窗口缩放与拖拽

- 拖拽区：`mouse_area` 经 `iced::window::drag`（已有 `Message::WindowDrag`）。
- 缩放：在窗口四缘与四角叠加无边框缩放带（上／下／左／右／东北／西北／东南／西南），命中后 `Message::WindowResizeStart(Direction)` → `iced::window::drag_resize(id, direction)`，释放 `Message::WindowResizeEnd`。缩放带不参与内容点击（`mouse_area` 只覆盖边缘 4—8 px），不新增常驻线程，不改变会话逻辑。
- 最大化切换：`Message::WindowToggleMaximize` 经 `iced::window::toggle_maximize`（已有）。

### D3 标题栏应用菜单按钮

- 主视图顶栏与自动化／插件市场两个辅助主视图顶栏（`main_view_header`／`aux_body` 共用顶栏）均把 `caption_menu_button` 放入按钮区，位于自绘窗控左侧；新任务草稿态无独立顶栏时同样渲染 48 px 轻量拖拽顶栏并带菜单按钮（复用 `main_window` 的 `Chrome`）。
- 菜单条目沿用 `CAPTION_MENU_GROUPS`（工作区动作／帮助动作／窗口动作）与 `caption_menu_run` 同一 `Effect` 执行路径；`workspace.open`／`window.close` 显式分派；Esc／背景点击关闭菜单（`caption_menu_overlay` 已有）。
- 菜单按钮与窗控按钮同一行、同一高度，列宽按 `header_layout` 计算，不进入原生窗控安全区（本仓自绘窗控，故安全区即按钮区右缘）。

### D4 系统菜单与窗口控制入口

- 自绘窗控按钮（`–`／`□`／`×`）与 `window::show_system_menu` 分工：按钮直执行对应动作；标题栏（或窗控按钮区）右键经 `Message::WindowSystemMenu` → `iced::window::show_system_menu(id)` 呼出系统菜单（还原／移动／大小／最小化／最大化／关闭），补足无边框窗口缺失的系统菜单入口。
- 系统菜单与自绘动作共用同一窗口服务，不新增共享可变单例。

### D5 最大化状态与内容圆角外沿

- `State` 增 `window_maximized: bool`（初始 `false`）；`Message::Resized(Size)` 已由 `events.rs` 接线，追加返回 `iced::window::is_maximized(id)` 的 `Task`，回写 `window_maximized`。
- `whcode-platform` 新增 Windows 构建号查询（`windows::os_build()`，`cfg(windows)`）与稳定口径 `desktop_corner_profile()` 返回 `DesktopCornerProfile`（`Windows11`／`Windows10`／`Unknown`），供 GUI 消费；非 Windows 返回 `Unknown`（不判平台）。
- 内容面板圆角按“Windows 11 普通窗口→圆角、Windows 11 最大化→直角、Windows 10→保持既有外圆角与完整弱边框、未知→保持改动前样式”裁决：`main_view_header` 与内容容器按 `content_corner_radius(chrome)` 取值，状态变化时单帧重绘。工作区外沿不新增伪最大化、不修改 work area bounds。

### D6 预算、验收与证据

- 前端预算（ADR-027）：空闲 1200×800 下 RSS ≤ 96 MB、线程 ≤ 24、句柄 ≤ 256、CPU ≤ 0.2% 单核，改动后以 `frontend-budget` 与 GUI 空闲测量复核。
- 验收形态（z.M.074）：无边框自绘标题栏、应用菜单按钮贴窗控、拖拽与八向缩放、Windows 10／11 × 普通／最大化四组合的内容圆角外沿矩阵（真机证据，登记 `artifacts/`）、`desktop_corner_profile` 与 `header_layout` 纯函数测试、`frontend-budget` 通过、桌面无 HTML／WebView。
- 证据层级：几何与状态机以本地单测；Windows 10／11 × 普通／最大化以真机截图与记录（CI 不跑桌面交互，`platform-verification` 的 `desktop` 输入按既有门控执行）。

## 3. 正负和解

- **正面**：四端外观与上游 Windows 桌面口径一致；无边框窗口保留 DWM 圆角与阴影；自绘窗控与系统菜单补足无边框入口；几何裁决可单测、可复现。
- **负面**：新增窗口缩放带与状态查询，GUI 交互面扩大；Windows 10／11 × 最大化四组合需真机取证，CI 不覆盖；Linux 无 DWM 圆角语义，按“保持既有外圆角”处理。
- **承担者**：用户承担一次真机四组合验收；维护者承担窗口状态与平台构建号查询的复审；桌面预算维持 ADR-027。
- **和解理由**：以“平台层查询构建号、GUI 只消费口径”替代“GUI 内判断平台或 UA”；以“几何纯函数＋真机四组合”替代“本地推断冒充平台结论”。

## 4. 已知限制与失效条件

1. **Windows Snap 分屏与系统全屏不等于最大化**：本 ADR 只按 `is_maximized` 裁决内容圆角，不宣称改变 Snap 或全屏的 DWM 外轮廓。失效条件：产品要求 Snap／全屏时外沿样式随状态变化时，补窗口状态枚举与样式矩阵并复审。
2. **Linux 无 DWM 圆角语义**：Linux 分支保持既有外圆角与完整弱边框，不套用 Windows 10/11 矩阵。失效条件：Linux 桌面环境（GNOME／KDE）出现明确的窗口外沿规范差异时，按目标环境补样式矩阵并复审。
3. **系统菜单与自绘窗控并存**：系统菜单由右键或显式入口呼出，自绘按钮直执行动作；若上游要求系统菜单常驻按钮或要求按钮几何与原生窗控完全一致，需按上游几何口径重算并复审。
4. **窗口缩放带与内容点击的边界**：缩放带只覆盖边缘固定像素，窗口过窄时先压缩拖拽区（`header_layout` 饱和到 0），不出现负宽度；若未来缩放带影响内容命中，改指针事件优先级并复审。
5. **iced／winit API 漂移**：`drag_resize`／`show_system_menu`／`is_maximized`／Windows `PlatformSpecific` 为 iced 0.14 API；升级 iced 或 winit 后先做 API 差异核对与 GUI 冒烟再复审。
6. **桌面交互不进 CI 硬门禁**：四组合真机证据由 `artifacts/` 登记，不作为 CI 通过判据。失效条件：要求桌面交互进 CI 时，补受控桌面测试通道并复审。

## 5. 三重时间

- **过去来源**：ADR-026 要求原生渲染、ADR-027 冻结 GUI 选型与预算；上游 `windows-titlebar-menu.md`／`windows-caption-menu-button.md` 定义 Windows 无边框标题栏与窗控几何；`window_controls_style()` 已预留非 macOS 自绘口径。
- **现在证据**（2026-12-29）：`main_window` 已定义 `Inline`／`System` 与 `header_layout`；`panels::main_view_header` 已渲染三按钮与拖拽区；`update` 已有 `WindowDrag`／`WindowMinimize`／`WindowToggleMaximize`／`WindowControlsClose`；iced 0.14 提供 `drag_resize`／`show_system_menu`／`is_maximized` 与 Windows `PlatformSpecific`（`undecorated_shadow`／`corner_preference`）；`whcode-platform::window` 为平台差异集中层。
- **将来失效条件**：上游改用 `titleBarOverlay` 之外的窗控协议、Windows 12 改变 DWM 圆角语义、iced 升级移除上述 API、或桌面预算被新增窗口状态面突破。

## 6. 复审触发（绑定命令＋判定）

| 触发 | 命令 | 判定 |
|---|---|---|
| 平台构建号查询漂移 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- arch-check` | 失败即复审（`whcode-platform` 新增模块须登记分层） |
| 标题栏几何或窗控漂移 | `cargo test -p whcode-gui` | 失败即复审（`header_layout`／`content_corner_profile` 测试） |
| 桌面预算突破 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- frontend-budget` | 失败即复审（ADR-027 预算） |
| 矩阵 z.M.074 漂移 | `cargo test -p whcode-tests --test frontend_parity` | 失败即先更新 `z.M.074` 锚点 |
| 文风或标准基线漂移 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- docs-style` 与 `standards-baseline` | 失败即复审 |
| 新 ADR 失效条件 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- adr-limits` | 失败即阻断（新 ADR 须含“已知限制／失效条件”承载节） |

## 7. 修订记录

- **2026-12-29（实现期，用户批准）**：`platform_specific` 需要按平台构造 iced 的
  `PlatformSpecific`（Windows 专属字段），而 GUI 不得写 `cfg`（NFR-101／`test_layering`）。
  方案：`whcode-platform` 新增可选依赖 `iced_core`（`0.14.0`，Cargo feature `iced`，默认
  关闭；NFR-102 特性隔离），导出 `window_platform_specific()`（Windows 下
  `undecorated_shadow: true`、`corner_preference: Round`，其余平台返回 iced 默认）；
  `whcode-gui` 增 `whcode-platform` 依赖并启用 `iced` feature（D1 已写 GUI 读取平台层
  函数），`architecture.toml` 的 `whcode-gui` `requires` 同步加入 `whcode-platform`。
  全部平台分支仍收敛于 `whcode-platform`。
- **2026-12-30（真机缺陷修复，用户指令）**：用户真机运行 Windows 默认 GUI 报告主视图右上角
  没有最小化／最大化／关闭按钮、窗口无法移动。根因有三：① 自绘窗控只挂在
  `main_view_header`（辅助主视图）与 `draft_drag_bar`（草稿态），对话页主视图的 `header`
  未渲染三按钮；② 拖动区只包标题文字列，工作区状态行与窗口顶缘留白不参与拖动；③ turn
  运行期冻结门未放行窗口拖动／缩放／窗控消息。修复：`panels::window_control_buttons` 统一
  三按钮（主视图、辅助主视图、草稿态共用，位于主菜单按钮右侧）；主视图顶栏追加三按钮，
  工作区状态行＋标题行整栏包入 `MouseArea`（按钮先捕获按下，不触发拖动），并叠加
  `window_drag_strip` 顶缘 24px 拖动带（在 `resize_bands` 之下，窗口顶角仍优先缩放）；
  `update` 冻结门放行窗口操作（运行期关闭不写草稿，避免等待 turn 线程持有的连接锁）。
  真机复现同时暴露 `ResizeHandle` 未覆写 `tag()`（默认“无状态”标签）的既有缺陷：主菜单
  覆盖层包住整壳后按位对齐把分隔条节点复用给无状态控件，`update` downcast 焦点状态即
  panic；已补 `tag() -> Tag::of::<FocusState>()`，主菜单打开／关闭不再崩溃。
- **2026-12-30（窗控贴边修订，用户指出“按钮位置错误，应该靠最上边”）**：上一轮把三按钮放在
  标题行右端，距窗口上缘约 64 逻辑像素、右缘约 24 逻辑像素，仍不贴窗口外沿。修订为
  `panels::window_caption_bar` 贴边窗控条：`caption_menu_button` 与
  `window_control_buttons` 统一 46×32 逻辑像素（对齐 Windows 原生 caption button 列宽／行高），
  四枚按钮共宽 190 逻辑像素、紧贴窗口上缘与右缘（0 内边距），主菜单仍在自绘窗控左侧；
  内容面板上内边距由 `SP_4`（16）改 `SP_5`（24），与外层 `SP_2`（8）合计 32，等于窗控条
  高度，使窗控条正好落在留白带内、不压住任何工作区内容；主视图、辅助主视图与草稿态统一
  不再内联窗控（macOS 系统窗控下仍保留顶栏主菜单入口）；`TOP_DRAG_STRIP_HEIGHT` 同步为 32，
  `resize_bands` 顶边让出右上角 190×6 区域、右边缩放带从窗控条下方开始以避免抢按钮点击。
  真机命中四枚按钮中心与三处拖动区，证据见 `artifacts/gui-titlebar-evidence-2026-12-30.md` §5。
