# Composer 模型思考档位（WHCode 适配，FR-839／T469）

- **状态**：大部分已落（2026-12-14）。档位声明、解析、选项地图、请求体应用与 GUI／Web 控件已接；
  非 OpenAI 兼容协议的档位形状未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/composer-model-thinking.md`。

## 1. 规则

- 档位按**模型声明**：`ProfileModel.thought_levels` 是 `{value,label}` 列表，顺序即选择顺序，
  有界（≤16 条、取值 ≤32 字符、禁空白与控制字符、去重）；`thought_level_default` 必须是声明
  成员，未声明档位时不得设置。
- `ProviderProfile::thought_levels(id)` 对未声明模型返回 `None`。
- `llm::resolve_thought_level`：显式值在声明内才生效；**失效值留空不补、不回退默认**；
  未请求取已校验默认；模型未声明时任何取值都不生效。
- 选项地图（`whcode-llm::http::option_map`）：受限 CEL 子集把档位值求值为 JSON 对象补丁，
  剖面加载期按每个声明档位校验，OpenAI 兼容请求体做顶层合并。成员访问与函数调用拒绝。
- 显式档位经 `LlmRequest.thinking_level` → `TurnRequest`／`LlmRunRequest` 贯通；CUI
  `llm run --thinking-level` 对未声明模型／档位／越界显式报错，不静默丢弃；Web 请求体接受
  `thinking_level`。
- GUI 对话面：模型选择＋按声明顺序的档位按钮组（“自动”＝不请求），换模型时未声明档位
  失效留空，换剖面清空并重读目录。Web 对话面：档位下拉（声明顺序、“自动”空值、默认预选、
  未声明隐藏）。

## 2. 未取得

- Ollama／Cohere 与 Anthropic／Gemini 等非 OpenAI 兼容协议的档位形状；
- API Key 输入面（见 `settings-model-provider-api-key-input.md`）。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 失效档位留空 | `git grep -n 'resolve_thought_level' crates/whcode-app/src/llm.rs` | 行为变化即复审 |
| 声明即顺序 | `git grep -n 'thought_levels' crates/whcode-llm/src/http/profile.rs` | 结构变化即复审 |
| 选项地图受限 | `git grep -n 'option_map' crates/whcode-llm/src/http` | 消失即复审 |
