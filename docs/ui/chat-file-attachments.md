# Composer 附件（WHCode 适配，FR-833／T463）

- **状态**：实现（2026-12-16）。分类与预览路由、上限校验、五协议请求编码、PDF 页数分支、
  四端输入接线与 Web 上传暂存已落；已知差异见 §3。
- **上游依据**：ZCode `82a618d4` 的 `docs/ui/chat-file-attachments.md`。

## 1. 已落

- 附件数量上限 **10**（ADR-112 §7 修订；单件 5 MiB、图片总量 20 MiB，超限拒绝不截断）。
- `media::classify_attachment`：魔数优先，扩展名／MIME 兜底；未知类型不被猜成图片或文档。
- `media::preview_target`：图片走图片对话框；文本／PDF／视频在右侧面板有 tab 时进 tab、
  移动壳弹窗；Office 仅桌面；其它类型明确不可预览。
- `media::normalize_composer_mime`：`.ts`／`.mts`／`.cts` 遇 `video/*` 按文本处理。
- 编辑态可选“同时重置文件”：`edit::apply_edit` 先写回被回退轮次前像再回退对话，
  文件恢复失败即中止且不产生回退事件；GUI 开关默认关、发送后复位。
- **请求编码（ADR-128）**：`whcode_app::attachments::prepare_attachments` 把附件分为
  进请求的图片与追加到提示词末尾的引用文字。图片按协议编码：OpenAI 兼容与 Cohere v2 用
  `image_url` Data URL、Anthropic 用 `image` 源块、Gemini 用 `inline_data`、Ollama 用
  消息级裸 base64；空 `images` 时五种协议请求体与纯文本时代一致。
- **PDF 页数（ADR-129）**：`lopdf =0.48.0`（默认特性关闭）只读 page tree；超过 10 页转
  引用文字并提示分页读取；解析失败或加密文档标注“页数不可读”，不猜页数。
- **脱敏与计量**：图片字节只进请求体，不写事件／日志／追踪；`TurnStarted` 只记
  `attachments`（件数）与 `attachment_bytes`（原始字节数）。工具与 assistant 消息不得
  携带图片（`validate_message_images` 显式拒绝）。
- **四端入口**：
  - GUI：Composer 附件面板与拖拽（既有）→ 发送时把工作区相对路径交给应用层读取，成功后清空；
  - TUI：`/attach <工作区相对路径>` 添加、`/detach` 清空，Chat 提交时随 `ChatExecutor` 发送；
  - CUI：`llm run --attach <路径>`（可多次）；
  - Web：`POST /api/attachments` 上传到进程内暂存（有界 40 MiB／64 件、每会话 20 MiB、
    FIFO 回收、重启丢失），对话页文件选择按钮上传，`/api/llm/run` 以 `attachment_ids` 引用。
- **一次性消费**：turn 结束即从暂存／Composer 移除；失败重试需重新附加（避免暂存长期驻留）。

## 2. 证据

| 范围 | 测试 |
|---|---|
| 五协议编码与纯文本不变 | `cargo test -p whcode-llm --locked --lib protocols`（31 项） |
| RFC 4648 编解码 | `cargo test -p whcode-llm --locked --lib base64` |
| 上限、PDF 页数、工具带图拒绝 | `cargo test -p whcode-app --locked --lib attachments`（10 项） |
| turn 端到端与事件计量 | `cargo test -p whcode-app --locked --lib attachments_reach` |
| Web 暂存与上传路由 | `cargo test -p whcode-web --locked --lib attachment`（8 项） |

## 3. 已知差异（有意）

- **PDF 正文不进入请求**：本应用未内置 PDF 文本抽取，模型只看到页数与引用提示（>10 页
  提示分页读取，≤10 页说明未发送内容）。上游随包 Python PDF 库不适用于本仓（ADR-107）。
- **文本附件不发送内容**：转引用文字并提示用 `read_file` 等工作区工具读取；避免把大文件
  直接塞进提示词挤占上下文。
- **Web 暂存进程内**：`serve` 重启后未消费附件丢失；上传通道 `POST /api/attachments`
  映射到 `llm.run` 面，不是独立能力面。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 附件上限仍为 10 | `git grep -n 'MAX_ATTACHMENTS' crates/whcode-app/src/media.rs` | 数值变化即复审 |
| 类型路由仍在 | `git grep -n 'preview_target' crates/whcode-app/src/media.rs` | 消失即复审 |
| 编辑重置先写回前像 | `git grep -n 'edit_replace' crates/whcode-app/src/commands.rs` | 消失即复审 |
| 五协议编码未漂移 | `cargo test -p whcode-llm --locked --lib protocols` | 任一线形状测试失败即复审 |
| PDF 失败不猜页数 | `cargo test -p whcode-app --locked --lib unreadable_pdf` | 出现猜测页数即复审 |
| 图片不进事件 | `cargo test -p whcode-app --locked --lib attachments_reach` | 事件含 base64 即复审 |
