# 主视图 48px 顶栏与左侧安全区（WHCode 适配，FR-849／T479）

- **状态**：部分实现（2026-12-14）。顶栏布局与安全区裁决、自动化／插件市场两个主视图
  骨架、帮助提示、侧栏收起入口已落；自绘窗控未启用（主窗口保留系统装饰）；插件市场
  数据源未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/automations-main-window-drag-region.md`
  （48px 拖动区、面包屑左／按钮区右、桌面三平台帮助按钮、Windows／Linux 自绘窗控、
  侧栏收起安全区）。本文件只登记 WHCode 的落点与差异，不复述上游全文。

## 1. 落点

| 关注点 | WHCode 实现 |
|---|---|
| 顶栏高度 | `whcode_gui::main_window::HEADER_HEIGHT`＝48 |
| 左侧安全区 | `main_window::leading_inset(sidebar_collapsed)`：收起＝120，展开＝0 |
| 几何分区 | `main_window::header_layout(total, chrome, buttons)`：安全区＋拖动区＋按钮区，按钮区不进入拖动区 |
| 表面与按钮 | `main_window::Chrome`：桌面显示帮助按钮；内联窗控风格才画最小化／最大化／关闭 |
| 辅助主视图 | `main_window::AuxView`（自动化、插件市场）；GUI 侧栏入口与 `Message::OpenAux`／`CloseAux` |
| 平台窗控风格 | `whcode_platform::window_controls_style()`（macOS 系统红绿灯，其余按上游为内联）；GUI 不判断平台 |

自动化主视图复用设置面板同源的只读任务快照（不调度、不 tick、无执行按钮）；插件市场
主视图当前只有显式空态。两视图都不渲染工作区顶栏，顶栏左侧为当前视图名（一级页面按
上游规则不显示多级面包屑）。

## 2. 与上游的差异（有意或未取得）

1. **自绘窗控未启用（有意差异）**：WHCode 的 iced 主窗口保留系统装饰，拖动与窗控由系统
   标题栏提供；再画一份自绘窗控会重复。`main_window` 已实现内联窗控的按钮与拖动区，
   注入 `WindowControls::Inline` 即可启用，当前注入 `System`。无边框窗口需要另行解决边缘
   缩放，登记为后续批次。
2. **侧栏收起（已落基础面）**：GUI 对话顶栏提供“隐藏／显示”切换；收起时不渲染侧栏、不预留
   264px 占位，主视图顶栏左侧按 `leading_inset` 让出 120px 安全区，展开时归零。真实左上角
   浮层（Logo／红绿灯组）在 WHCode 中由系统标题栏承担，故安全区当前只作用于主视图顶栏。
3. **插件市场数据源未接入（未取得）**：没有插件目录或安装面，主视图只显示显式空态，
   不伪造列表。
4. **Web 与手机远控不渲染该顶栏**：两者是独立前端，本组件只属桌面 GUI；`Surface` 的
   负例测试固定这一边界。

## 3. 证据

- `main_window::tests::leading_inset_follows_sidebar_state`：安全区收起／展开对照。
- `main_window::tests::only_desktop_renders_header`：Web／手机不渲染负例。
- `main_window::tests::inline_controls_are_reachable_without_covering_drag_region`：
  三窗控按钮可达，按钮区与拖动区几何不重叠。
- `main_window::tests::system_controls_hide_inline_buttons_but_keep_help`：macOS 形态。
- `main_window::tests::collapsed_sidebar_reserves_leading_space_and_layout_stays_bounded`：
  窄窗口饱和，不出现负宽度或越界。
- `tests::aux_view_opens_with_main_header_and_closes`、`tests::selecting_workspace_view_leaves_aux_view`：
  视图打开／帮助／返回与状态复位。
- `whcode-platform::window::tests::style_matches_platform`：平台风格与本机一致。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 顶栏高度仍为 48 | `git grep -n 'HEADER_HEIGHT: f32 = 48' crates/whcode-gui/src` | 变化即复审 |
| 安全区仍随侧栏状态 | `git grep -n 'leading_inset' crates/whcode-gui/src` | 消失或不再区分状态即复审 |
| 按钮区仍独立于拖动区 | `git grep -n 'buttons_start' crates/whcode-gui/src` | 消失即复审 |
| 平台分支仍在平台层 | `git grep -n 'target_os' crates/whcode-gui/src` | 有命中即违反分层，复审 |
| 主视图仍替代工作区顶栏 | `git grep -n 'main_view_header' crates/whcode-gui/src` | 消失即复审 |
