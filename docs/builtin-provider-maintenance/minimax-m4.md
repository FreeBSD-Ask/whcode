# MiniMax M4 供应商登记（WHCode，FR-838／T468）

- **状态**：登记（2026-12-14）。WHCode 不内置 MiniMax M4 条目；经 OpenAI 兼容剖面声明。
- **上游依据**：ZCode `82a618d4` 的 `docs/builtin-provider-maintenance/minimax-m4.md`。

## 1. WHCode 现状

剖面由用户级 `profiles.json` 声明（ADR-031），模型清单、上下文与能力来自剖面；仓库不保存
供应商模型名。协议层按剖面声明的 `api.type` 选择，OpenAI 兼容路径已覆盖 MiniMax。

## 2. 差异与理由

内置目录与用户目录的双轨会制造两个事实源；WHCode 只保留用户剖面一个事实源。代价是首次
配置需要手填；收益是不随上游目录漂移而失效，也不把供应商入口塞进离线二进制。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 目录仍来自剖面 | `git grep -n 'profiles.json' crates/whcode-bin/src` | 出现内置目录即复审 |
| 协议按剖面选择 | `git grep -n 'api_type' crates/whcode-llm/src/http/profile.rs` | 消失即复审 |
