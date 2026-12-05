# 测试模型：SenseNova 6.8 Flash Lite

**日期**：2026-10-21 | **用途**：开发期联调与验收测试 | **来源**：SenseNova 官方文档（访问日期 2026-10-21）

本文件记录用户提供的测试模型接入方式与能力边界，供 `whcode-llm` 联调、图像输入测试与
事件追踪用例使用。它**不是**产品默认供应商决策，也不构成任何可用性承诺。

## 1. 模型定位

SenseNova 6.8 Flash Lite（`sensenova-6.8-flash-lite`）是轻量级**原生多模态智能体模型**，
官方定位为面向真实复杂任务，适配数据分析与复杂信息呈现；支持文本对话、图像输入、
函数调用、流式输出与思考模式（来源：`https://www.sensenova.cn/models`、
`https://platform.sensenova.cn/docs`）。

## 2. 接入参数

| 项 | 值 |
|---|---|
| Base URL | `https://token.sensenova.cn/v1` |
| 对话端点 | `POST https://token.sensenova.cn/v1/chat/completions` |
| 模型 ID | `sensenova-6.8-flash-lite` |
| 鉴权 | `Authorization: Bearer <API_KEY>` |
| 上下文 | 256K（用户提供；官方模型总览未单列 6.8 的上下文值，标 `[待验证]`） |
| 最大输出 | 64K（官方参数 `max_tokens` 默认 65535，范围 `[1, 65536]`） |
| 思考强度 | `max`（官方 `reasoning_effort` 支持 `low`/`medium`/`high`/`max`/`none`，默认 `high`） |
| 图像输入 | 支持，见 §3 |

凭据**只**存放在本地 `local/sensenova.env`（`local/` 已被 `.gitignore` 忽略）；
禁止写入仓库文件、日志、事件载荷、测试夹具或提交信息。

## 3. 图像输入

官方文档说明：当 `content` 为内容块数组时，可用 `image_url` 类型传入图像，并与文本组合。
`image_url.url` 支持两种形式：

1. **公网 URL**：可公开访问的图片链接；
2. **Base64 Data URL**：`data:image/{format};base64,{data}`，其中 `{format}` 为 `png`、`jpeg`
   或 `webp` 等 MIME 子类型。

支持的图片格式：**JPG、JPEG、PNG、WebP**（`image/jpg`、`image/jpeg`、`image/png`、
`image/webp`）。

请求形态示例（字段名以官方文档为准）：

```json
{
  "model": "sensenova-6.8-flash-lite",
  "messages": [
    {
      "role": "user",
      "content": [
        { "type": "text", "text": "描述这张图片" },
        { "type": "image_url", "image_url": { "url": "data:image/png;base64,<BASE64>" } }
      ]
    }
  ],
  "thinking": { "type": "enabled" },
  "reasoning_effort": "max",
  "max_tokens": 65536
}
```

**限制说明**：Token Plan 官方页面未列明图片张数与总大小上限；SenseCore 原生图文对话文档
（面向多模态模型）写的是“最多 6 张图片、单请求总大小小于 45 MB”。该数值**不能**直接
当作 6.8 Flash Lite 的承诺，实际限制以接口错误响应为准，联调时按 `[待验证]` 记录。

## 4. 其他可用能力

- **流式输出**：`stream: true`，SSE 以 `data: [DONE]` 结束；`stream_options.include_usage`
  可返回用量。
- **思考模式**：默认开启；`reasoning_effort` 取 `low`/`medium`/`high`/`max`/`none`。
  官方 Token Plan 文档把 `thinking` 写成字符串，但**实测该端点要求对象**
  `{"type": "enabled"}`；传字符串会返回 400 `invalid arguments`。思考内容与最终输出共享
  `max_tokens` 配额。
- **函数调用**：标准 `tools`/`tool_choice`/`tool_call_id` 流程；工具结果以 `role: tool` 回传。
  **2026-10-29 实测确认可用**（见 §6.1）：OpenAI 兼容 function calling 原生支持，
  无需 JSON 协议模拟。
- **结构化输出**：`response_format: {"type": "json_object"}`；官方建议提示词中包含 `json`
  关键字并提供示例，且不要与思考模式同时依赖。
- **采样参数**：`temperature` 默认 1、`top_p` 默认 1、`n` 范围 1—7、`seed` 为 Beta。

## 5. 测试约定

1. 图像用例使用小图（建议 ≤ 1 MB），优先 Base64 Data URL，避免外网依赖；公网 URL 用例单独标记。
2. 每次调用记录：模型 ID、思考强度、`max_tokens`、是否流式、图像数量与字节数、耗时、用量。
3. 追踪默认 `redacted`；凭据与图片内容不得进入日志或事件正文（FR-203、D-05）。
4. 上下文 256K 与图片限制均先标 `[待验证]`，取得实测后再写入结论。
5. 额度与限流以平台账户页为准；测试失败不得以“供应商问题”跳过验收，需记录错误码与响应。

## 6. 实测记录（2026-10-21）

用 `local/probe_sensenova_schema.py`、`local/probe_thinking.py` 与
`local/test_sensenova_vision.py` 在本机验证，凭据来自 `local/sensenova.env`：

| 用例 | 结果 |
|---|---|
| 纯文本最小请求 | 200 |
| `image_url` 为对象 `{"url": data_url}` | 200，识别红色圆形 |
| `image_url` 为字符串 data URL | 200，识别红色圆形 |
| `type: image_base64` | 400 `invalid content`（该端点不接受此形态） |
| `thinking: "enabled"`（字符串） | 400 `invalid arguments` |
| `thinking: {"type":"enabled"}` | 200，返回 `reasoning_content` |
| `reasoning_effort: "max"` | 200，返回 `reasoning_content` |
| 图像理解（320×160 PNG，文字 `WHCODE-42` + 红色圆） | 输出 `文字=WHCODE-42`、`主色=红色`；用量 prompt 179 / completion 173 / reasoning 158 |

**结论**：图像输入可用，推荐 `content` 内容块 + `image_url` 对象 + `data:image/png;base64,...`；
思考参数用对象形态。图片张数与总大小上限仍未实测，保持 `[待验证]`。

### 6.1 函数调用实测（2026-10-29）

用 `local/probe_sensenova_tools.py`（探针不入库）验证，凭据来自 `local/sensenova.env`，
双工具定义（`read_file`/`list_dir`），全部 OpenAI 兼容请求形态：

| 用例 | effort | 结果 |
|---|---|---|
| T1 单工具触发（“读取 src/main.rs”） | max | 200；`finish_reason: "tool_calls"`；`tool_calls[0]` 含 `id`（`call_` 前缀）、`type: "function"`、`function.name`、`function.arguments` 为**可解析 JSON 字符串** `{"path": "src/main.rs"}`；耗时 1.67s |
| T2 工具结果回传（`role:"tool"` + `tool_call_id`） | low | 200；`finish_reason: "stop"`；模型基于回传内容产出最终文本——多轮工具消息格式可用 |
| T3 双工具选择（“只列目录不读文件”） | low | 200；正确选择 `list_dir`（非 `read_file`），参数 `{"path": "docs"}` 正确 |
| T4 `tool_choice: "none"` | low | 200；未产生 tool_calls，直接文本回答——`tool_choice` 控制可用 |

**结论（P0-2 前置解除）**：sensenova-6.8-flash-lite **原生支持 OpenAI 兼容 function calling**，
`tools`/`tool_choice`/`tool_call_id`/`role:"tool"` 全链路可用，P0-2 工具系统 ADR 无需
JSON 协议模拟或换供应商方案。

### 6.2 函数调用补遗（2026-11-05，长线计划 B1）

用 `local/probe_sensenova_b1.py`（探针不入库）补三场景 + thinking 开关对照：

| 用例 | tool_choice | thinking | 结果 |
|---|---|---|---|
| P1 `tool_choice: "required"` | `"required"` | enabled | 200；`tool_calls`（read_file，参数正确）；`reasoning_content: None` |
| P2 指定函数名 read_file | `{"type":"function","function":{"name":"read_file"}}` | enabled | 200；正确调用 read_file；`reasoning_content: None` |
| P3 指定函数名 list_dir | 同上但 `list_dir` | enabled | 200；正确调用 **list_dir**（非 read_file）——**指定≠首个**；`reasoning_content: None` |
| P4 required + thinking off | `"required"` | disabled | 200；`tool_calls` 正常（thinking off 不阻塞工具调用）；`reasoning_content: None` |

**结论**：`tool_choice: "required"` 与指定函数名**原生可用**；指定 list_dir 时正确选择
非首函数——工具排序无关、指定生效。`reasoning_content` 在 tool_calls 响应中始终为 None
（4 场景 + thinking 开/关均如此，与 §6.1 T1 观察一致）——**确认为该模型在工具调用
路径上的稳定行为**，不再标 `[待验证]`。

**行为观察（更新）**：
- ~~tool_calls 响应未见 `reasoning_content`~~ → **已确认**（6.2 四场景复现，thinking 开/关均无）；
- `tool_choice: "none"` 时 prompt 用量偏低 → 维持 `[待验证]`；
- content 为空/换行（工具调用正文为空） → 维持（6.2 全部复现）。

**行为观察（标 `[待验证]`，是否一致复现未多次采样）**：

- `tool_choice: "none"` 时 prompt 用量 56 tokens（对照含工具定义的 403—475），
  疑似服务端此时不把工具 schema 注入 prompt；
- tool_calls 响应未见 `reasoning_content` 字段（与 2026-10-21 纯文本响应不同），
  思考内容可能被服务端内部消费；
- T1 `content` 为两个换行符（工具调用响应正文为空，仅 `tool_calls` 有值）。

## 6.1 冒烟判据与思考通道（2026-11-17 实测）

`whcode-xtask smoke-sensenova`（FR-764，T457 迁 Rust）以“`choices[0].message.content` 非空”为通过判据。
2026-11-17 复测发现该判据在默认参数下**永不可能通过**，根因不是服务不可用，而是思考通道
吃光 token 预算：

| 请求 | content 长度 | reasoning 长度 | finish_reason |
|---|---|---|---|
| `max_tokens=16`（原脚本） | 0 | 53 | `length` |
| `max_tokens=64` | 0 | 209 | `length` |
| `max_tokens=128` | 0 | 471 | `length` |
| `max_tokens=16` ＋ `reasoning_effort: "none"` | 2（`OK`） | 0 | `stop` |
| `max_tokens=16` ＋ `thinking: {"type":"disabled"}` | 2（`OK`） | 0 | `stop` |

两条结论：

1. 该模型默认开启思考，正文预算随 `max_tokens` 增大仍被思考填满；判据类请求必须显式关闭
   思考（`reasoning_effort: "none"`，属 AGENTS.md §3.1 列出的合法值）。
2. 本端点当前把思考内容放在 `message.reasoning`（对象键表为 `reasoning`／`role`），
   本文档上文“返回 `reasoning_content`”的表述对应旧版模型，按现行实测改为 `reasoning`；
   是否需要两者兼容由 `whcode-llm` 适配层决定（不在纯文本冒烟范围内）。

脚本已按此修复：请求带 `reasoning_effort: "none"`，归档新增 `reasoning_chars` 与
`finish_reason` 两个诊断量（只记数值，不落正文）。修复后冒烟 PASS（849 ms，
prompt=62／completion=2），证据 `artifacts/sensenova-smoke.json`。

## 7. 官方来源

- 模型总览与定位：`https://www.sensenova.cn/models`
- Token Plan 与模型清单、API 参数：`https://platform.sensenova.cn/docs`
- 原生图文对话（图片张数与大小限制的参考来源）：`https://console.sensecore.cn/micro/help/docs/model-as-a-service/nova/vision/ChatCompletions/`
- OpenAI 兼容模式说明：`https://www.sensecore.cn/help/docs/model-as-a-service/nova/overview/compatible-mode`
