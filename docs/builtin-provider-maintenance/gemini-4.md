# Gemini 4 供应商登记（WHCode，FR-838／T468）

- **状态**：登记（2026-12-14）。WHCode 没有内置供应商目录，不内置 Gemini 4 条目；
  Gemini 协议本身已实现（`whcode-llm::http::protocols::Gemini`）。
- **上游依据**：ZCode `82a618d4` 的 `docs/builtin-provider-maintenance/gemini-4.md`。

## 1. WHCode 现状

- 剖面（profile）由用户级 `profiles.json` 声明（ADR-031），模型目录、上下文上限、能力徽标
  都来自剖面；仓库不保存供应商账号或模型清单。
- Gemini 协议支持：`api.type = gemini`，请求带 `alt=sse`，工具调用与思考签名往返已实现
  （`LlmToolCall.thought_signature`）。
- 上游的 `google-interactions`／`google-generative-ai` 两个 `api.type` 别名未实现；
  WHCode 只认 `gemini` 一种入口。

## 2. 差异与理由

内置目录会把供应商的模型名、revision 与上下文参数固化进二进制，用户无法在不发版的情况下
更新；WHCode 选择“协议在代码、目录在用户配置”。代价是用户需要自己填写模型条目；收益是
不强制联网、不内置账号入口，凭据永远不落库。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 剖面仍是目录来源 | `git grep -n 'profiles.json' crates/whcode-bin/src` | 出现内置目录即复审 |
| Gemini 协议仍在 | `git grep -n 'Protocol::Gemini' crates/whcode-llm/src` | 消失即复审 |
| 无内置凭据 | `git grep -n 'api_key' crates/whcode-llm/src/http/profile.rs` | 出现明文默认值即违反 NFR-218 |
