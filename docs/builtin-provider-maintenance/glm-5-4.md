# GLM-5.4 供应商登记（WHCode，FR-838／T468）

- **状态**：登记（2026-12-14）。WHCode 不内置 GLM-5.4 条目与 500 000 上下文参数；
  智谱协议经 OpenAI 兼容剖面声明。
- **上游依据**：ZCode `82a618d4` 的 `docs/builtin-provider-maintenance/glm-5-4.md`。

## 1. WHCode 现状

- 剖面由用户级 `profiles.json` 声明（ADR-031）：`base_url`、模型条目、上下文与能力均由
  用户填写；代码不硬编码供应商模型名。
- 子代理 Coding Plan 的 Flash 规则已在 `whcode_app::subagent_model` 实现：父模型为
  GLM-5.4／GLM-5.3 时切 GLM-5.3-Flash 并补最高档，目录缺失则回退继承。

## 2. 差异与理由

上游把上下文长度与模型清单内置；WHCode 把它们留给剖面，避免二进制内的供应商目录过期。
代价：用户需自行声明 500 000 上下文等参数（配置错误会显式失败，不静默猜测）。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| Flash 规则仍在 | `git grep -n 'GLM-5.3-Flash' crates/whcode-app/src/subagent_model.rs` | 消失即复审 |
| 目录仍来自剖面 | `git grep -n 'profiles.json' crates/whcode-bin/src` | 出现内置目录即复审 |
