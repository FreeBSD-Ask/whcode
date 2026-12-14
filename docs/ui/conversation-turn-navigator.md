# 轮次导航 rail（WHCode 适配，FR-834／T464）

- **状态**：部分实现（2026-12-14）。GUI 左侧 query rail 已落；Web／CUI 对等未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/conversation-turn-navigator.md`。

## 1. 已落

- 仅在**两个及以上**可导航 query 且内容宽度 **≥800px** 时显示；低于阈值完全隐藏，
  不预留占位。
- 条宽基准 8px，悬停峰值 24px，相邻条间距按 20.4／15px 递减（山峰形）。
- 点击按相对偏移滚动到对应 query 的投影锚点（滚动区 ID＋`snap_to`），不重建行。
- rail 条目与 turn 头同序：顺序来自投影行，不由前端另排。

## 2. 未取得

- Web／CUI 的对等 rail；
- 键盘导航与焦点环（当前只有鼠标点击）；
- 真实长会话的滚动定位 e2e。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 阈值仍为 800px／2 条 | `git grep -n 'rail' crates/whcode-gui/src/lib.rs` | 规则变化即复审 |
| 投影锚点仍是唯一来源 | `git grep -n 'snap_to' crates/whcode-gui/src/lib.rs` | 消失即复审 |
