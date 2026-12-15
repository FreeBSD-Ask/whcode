# 轮次导航 rail（WHCode 适配，FR-834／T464）

- **状态**：实现（2026-12-15，GUI 面）。GUI 左侧 query rail 已落；Web 以投影行顺序渲染、
  不设独立 rail，TUI 六视图不含对话视图，二者登记为差异。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/conversation-turn-navigator.md`。

## 1. 已落

- 仅在**两个及以上**可导航 query 且内容宽度 **≥800px** 时显示；低于阈值完全隐藏，
  不预留占位。
- 条宽基准 8px，悬停峰值 24px，相邻条间距按 20.4／15px 递减（山峰形）。
- 点击按相对偏移滚动到对应 query 的投影锚点（滚动区 ID＋`snap_to`），不重建行。
- rail 条目与 turn 头同序：顺序来自投影行，不由前端另排。
- Web 对话页不画独立 rail：投影行（turn 头／用户输入）按同一顺序直出，滚动定位由浏览器
  原生能力承担；不在 Web 侧复制 GUI 阈值与几何。
- 编辑与 rail 的交互：编辑入口只在 `can_edit=true` 的最后一条用户输入出现，回退后由投影
  重算 turn 边界，rail 随投影行更新，不缓存旧顺序。

## 2. 未取得与差异

- Web 独立 rail 与键盘导航／焦点环（桌面 GUI 专属；Web 移动壳以滚动为主）；
- 真实长会话的滚动定位 e2e（当前以阈值、山峰宽度与跳转偏移单测覆盖）。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 阈值仍为 800px／2 条 | `git grep -n 'rail' crates/whcode-gui/src/lib.rs` | 规则变化即复审 |
| 投影锚点仍是唯一来源 | `git grep -n 'snap_to' crates/whcode-gui/src/lib.rs` | 消失即复审 |
| Web 不复制 rail 几何 | `git grep -n 'snap_to' crates/whcode-web` | 出现即复审 |
