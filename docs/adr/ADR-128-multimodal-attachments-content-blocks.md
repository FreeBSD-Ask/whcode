# ADR-128：多模态附件输入的内容块与五协议编码（FR-833／T463）

- **状态**：已批准（2026-12-15，用户指令：五协议一次做齐）
- **关联**：FR-833（Composer 附件与编辑态）、T463／Check 535、ADR-031（线协议注册表）、
  ADR-088（真实协议工具调用）、ADR-123（4.2.0 基线）、ADR-014（Web 无第三方渲染库）
- **上游依据**：ZCode `82a618d4` 的附件管线（Composer 上限 10、逐类类型与字节上限、
  PDF 超 10 页转引用文字、预览按类型路由）；上游随包 Python PDF 库不适用于本仓
  （ADR-107 全仓 Rust），故只取行为口径，不取实现。

## 1. 问题

1. **模型请求只有纯文本**：`LlmMessage.content` 是 `String`，图片附件只能选择、预览与
   读取字节，无法送到模型；用户意图“发图给模型”在当前实现里不可达。
2. **五协议编码不同**：OpenAI 兼容用 `content` 数组＋`image_url`（Data URL）；Anthropic
   用 `image` 源块；Gemini 用 `inline_data`；Ollama 用消息级 `images` 裸 base64；Cohere
   v2 用 `image_url` 内容块。把任一形状硬套到其他协议会被对端拒绝或静默忽略。
3. **体积与脱敏**：base64 使体积膨胀约 33%；若把图片内容写进日志／事件／追踪，会把
   用户材料复制到持久层，与 `redacted` 口径冲突。

## 2. 决策

### 2.1 数据模型：文本与图片分离，空图片时编码不变

- `LlmMessage` 增 `images: Vec<ImageAttachment>`（additive）；`content` 仍是文本。
- `ImageAttachment { media_type: ImageMediaType, data_base64: String }`；
  `ImageMediaType` 只允许 `png`／`jpeg`／`webp`（与测试模型指南一致），其他类型在
  应用层拒绝，不靠协议层兜底。
- **空 `images` 时五种协议的请求体与现状逐字节一致**——纯文本调用不受影响，回归面收敛。

### 2.2 上限与校验在应用层

- 数量 ≤10（`media::MAX_ATTACHMENTS`）；单件解码后 ≤5 MiB；总量解码后 ≤20 MiB
  （复用 `media` 既有常量）。校验发生在构造请求之前，超限显式报错，不截断。
- `data_base64` 在内存中有界：编码后长度以解码上限计算，不做无界拼接。

### 2.3 五协议编码（同一消息在五种线上表示）

| 协议 | 编码 |
|---|---|
| OpenAI 兼容 | `content` 数组：`{"type":"text","text":...}` ＋ `{"type":"image_url","image_url":{"url":"data:<mime>;base64,<data>"}}` |
| Anthropic | `content` 数组：`{"type":"text","text":...}` ＋ `{"type":"image","source":{"type":"base64","media_type":...,"data":...}}` |
| Gemini | `parts` 数组：`{"text":...}` ＋ `{"inline_data":{"mime_type":...,"data":...}}` |
| Ollama | 消息级 `images: ["<base64>", ...]`（裸字符串，无 Data URL 前缀），`content` 保持文本 |
| Cohere v2 | `content` 数组：`{"type":"text","text":...}` ＋ `{"type":"image_url","image_url":{"url":"data:<mime>;base64,<data>"}}` |

- 工具消息与 assistant 工具调用消息**不得携带图片**（模型不会读回工具结果里的图；
  出现即应用层拒绝，不静默丢弃）。
- 协议层不做二次校验；非法 `media_type` 由应用层挡在前面。

### 2.4 脱敏与计量

- 图片内容只进请求体：不写事件、不写日志、不进追踪；事件与审计只记**数量、类型与
  字节数**。
- `joined_content` 与本地 token 估算只按文本（图片不计入估算，必要时在结果里标注
  “估算不含图片”，不冒充精确值）。

### 2.5 Web 上传通道：专用路由与进程内暂存（2026-12-16 用户批准）

- **冲突**：`/api/llm/run` 请求体上限 1 MiB（`security::MAX_MESSAGE_BYTES`），附件单件
  上限 5 MiB，base64 又膨胀约 33%——内联发送在 Web 端不可行。
- **通道**：新增 `POST /api/attachments`（`session`＋`name`＋`data_base64`）。该路由的
  请求体上限单独放宽为 `MAX_ATTACHMENT_UPLOAD_BYTES`（7 MiB＋128 KiB 余量）；其余路由
  仍为 1 MiB。`serve` 读循环在读取阶段按请求行路径选择上限（`message_limit_for_path`），
  不是全局放宽。
- **暂存**：进程内有界 `AttachmentStash`——总量 40 MiB、64 件，FIFO 回收最旧项；每会话
  累计 20 MiB（与单请求图片总量同值）。不落盘、不跨进程；`serve` 重启后未消费附件丢失
  （已知限制，用户重传）。`/api/llm/run` 以 `attachment_ids` 引用，ID 与会话绑定（跨会话
  resolve 统一报“不存在或已过期”，不泄漏他会话存在性）。
- **一次性消费**：turn 结束即移除（成功或失败都移除，失败重试需重传）——避免暂存长期
  驻留；GUI／TUI 的 Composer 列表成功后同样清空。
- `/api/attachments` 在路由映射中归 `llm.run` 面（它是该面的输入通道，不是独立能力面）。

### 2.6 PDF 附件：只取页数，正文不进入请求（2026-12-16 用户批准）

- 页数判定用 `lopdf`（ADR-129，纯 Rust，只读 page tree）；**≤10 页与 >10 页都不发送
  正文**（本应用未内置 PDF 文本抽取，ADR-107 不引 Python 库）。>10 页的引用文字带页数并
  提示分页读取；≤10 页说明未发送内容；解析失败／加密文档标“页数不可读”，不猜页数。
- 该差异在上游对等矩阵登记为“有意差异”：模型看到页数与引用提示，而不是 PDF 全文。
- 文本／视频／Office／其它附件同理转引用文字（提示用 `read_file` 读取），不把大文件塞进
  提示词。

### 2.7 工具消息带图即拒绝

- `validate_message_images` 在每步请求前检查：assistant／tool／system 消息携带图片即
  `invalid_state`（显式拒绝，不静默丢弃）。应用层自身从不在非 user 消息构造图片。

## 3. 负向与承担者
- **体积**：base64 膨胀约 33%，10 张 5 MiB 图片可产生约 66 MiB 请求体；承担者是用户
  与对端服务，界面在超限时显式提示（不自动压缩、不静默截断）。
- **内存**：请求体在内存中构建，峰值与附件总量同阶；受 20 MiB 上限约束，不建缓存。
- **模型能力**：不支持图片的模型会返回 4xx；如实上报错误码与消息，不回退成纯文本重试
  （避免用户以为图片已送达）。
- **供应链**：无新增依赖（base64 编解码在 `whcode-llm` 内实现，RFC 4648 §10 向量覆盖）。
- **Web 暂存**（§2.5）：进程内状态——重启丢附件、双会话各占一份内存（峰值 2×20 MiB）；
  上传通道放宽体上限到 7 MiB（仅该路径），承担者是 Web 服务的请求缓冲。
- **PDF 差异**（§2.6）：模型读不到 PDF 正文；承担者是需要正文的用户——须自行提供文本或
  按页读取。这是 ADR-107（无 Python 工具链）与 ADR-129（只取页数）共同的下界。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 只有五种编码路径 | `git grep -n 'ImageMediaType' crates/whcode-llm/src` | 新增协议未登记编码即复审 |
| 空图片路径不变 | `cargo test -p whcode-llm --locked --lib text_only_requests_are_unchanged` | 失败即复审 |
| 图片不进日志 | `git grep -n 'data_base64' crates/whcode-app/src crates/whcode-llm/src` | 出现在事件／日志写入即复审 |
| 上限仍由应用层裁决 | `git grep -n 'MAX_TOTAL_ATTACHMENT_BYTES' crates/whcode-app/src/media.rs` | 消失即复审 |
| 上传路由上限独立 | `cargo test -p whcode-web --locked --lib attachment_upload_route_gets` | 默认路径被放宽即复审 |
| 暂存有界 | `cargo test -p whcode-web --locked --lib attachments` | 出现无界累积即复审 |
| 一次性消费 | `cargo test -p whcode-web --locked --lib attachment` | 移除语义消失即复审 |

## 5. 已知限制与失效条件

- **PDF 正文不送达**：≤10 页与 >10 页都只给引用文字（§2.6）；失效条件——出现内置 PDF
  文本抽取或五协议补齐文档块时，本限制作废并须重排引用文字分支。
- **Web 附件重启即丢**（§2.5）：`serve` 重启后未消费附件不存在；失效条件——上传改为落盘
  持久化并补生命周期治理时重写 §2.5 与暂存有界复审项。
- **图片模型能力差异**：不支持图片的模型回 4xx，不回退重试（§3）；失效条件——引入模型能力
  探测与协议级降级策略时重审。
- **base64 体积上限**：单件 5 MiB 是请求体与内存的现实下界；失效条件——引入附件压缩或引用式
  传参时重排上限与事件计量。
