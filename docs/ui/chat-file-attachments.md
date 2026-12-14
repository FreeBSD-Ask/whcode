# Composer 附件（WHCode 适配，FR-833／T463）

- **状态**：部分实现（2026-12-14）。附件分类、预览路由与编辑回滚已落；选择／拖拽 UI 与
  上传接线未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/chat-file-attachments.md`。

## 1. 已落

- 附件数量上限 **10**（ADR-112 §7 修订；总量 20 MiB 仍是实际约束，超限拒绝）。
- `media::classify_attachment`：魔数优先，扩展名／MIME 兜底；未知类型不被猜成图片或文档。
- `media::preview_target`：图片走图片对话框；文本／PDF／视频在右侧面板有 tab 时进 tab、
  移动壳弹窗；Office 仅桌面；其它类型明确不可预览。
- `media::normalize_composer_mime`：`.ts`／`.mts`／`.cts` 遇 `video/*` 按文本处理。
- 编辑态可选“同时重置文件”：`edit::apply_edit` 先写回被回退轮次前像再回退对话，
  文件恢复失败即中止且不产生回退事件；GUI 开关默认关、发送后复位。

## 2. 未取得

- 附件选择与拖拽 UI（当前只有“@ 文件”候选插入提示词，不是附件）；
- 上传接线与随请求发送附件内容；
- PDF 超过 10 页转引用文字并提示分页读取（需要外部页数探测，未引入依赖）。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 附件上限仍为 10 | `git grep -n 'MAX_ATTACHMENTS' crates/whcode-app/src/media.rs` | 数值变化即复审 |
| 类型路由仍在 | `git grep -n 'preview_target' crates/whcode-app/src/media.rs` | 消失即复审 |
| 编辑重置先写回前像 | `git grep -n 'edit_replace' crates/whcode-app/src/commands.rs` | 消失即复审 |
