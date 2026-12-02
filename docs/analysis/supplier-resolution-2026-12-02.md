# 供应商解析链审计（T452／FR-823）

- **日期**：2026-12-02
- **范围**：模型目录、能力徽标、发送／切换／恢复三条解析路径；Coding Plan 的可选性口径。
- **判据**：三条路径收敛到同一解析函数；未注册名不静默回落；目录缺失回退自由输入；
  能力徽标为闭集声明；凭据不落库、可撤销。

## 1. 三条路径的实际落点

| 路径 | 入口 | 解析动作 | 失败行为 |
|---|---|---|---|
| 发送 | `whcode_app::llm::run`、`whcode_app::turn::run_turn` | `ProviderRegistry::find(provider)` | `invalid_state`，消息列出已注册名与未注册原因 |
| 切换 | `whcode_app::llm::model_catalogue`、`llm.models` 摘要 | 只遍历 `registry.profiles()`，选择器取值来自该目录 | 未接线剖面 → `invalid_state`；不返回空清单冒充可用 |
| 恢复 | 会话 `model` 字段 → 再次发送 | 仍走发送路径的 `find(provider)`；`model` 为空回退 `profile.model` | 与发送一致 |

结论：没有第二套查找逻辑；切换与恢复产生的取值最终都经过发送路径的同一 `find`。
证据位置：`crates/whcode-app/src/llm.rs`（`run`、`model_catalogue`）、
`crates/whcode-app/src/turn.rs`（`run_turn_inner`）、`crates/whcode-bin/src/llm_provider.rs`
（`model_summary`）。

## 2. 目录缺失的回退

剖面未声明 `models` 时，`ProfileCatalogue.models` 为空，前端回退自由输入，不拒绝既有
用法（默认值可见、可改、可撤销）。目录非空时默认模型必须是成员，由
`ProviderProfile::validate_models` 拒绝越界取值。

## 3. 能力徽标（T452）

`ProfileModel.capabilities` 是**声明式元数据**，闭集为
`tools`／`vision`／`reasoning`／`long_context`（`MODEL_CAPABILITIES`）。

- 未知徽标与重复徽标由 `validate_models` 拒绝；
- 未声明即空，前端显示“未声明”，不推断为“无能力”；
- 徽标随 `ModelOption` 进入 `llm.models` 摘要（`id(徽标,…)`）与 Web `/api/llm/models`；
- 声明不等于实测：证据以 `docs/guides/test-model-sensenova.md` 等实测记录为准（NFR-222）。

## 4. Coding Plan 的口径

不新建账户或订阅子系统（NFR-218：不强制账户与联网）。ZCode 的 Coding Plan 在本仓库
按**剖面承载**：

- 可选：无剖面即离线默认，不强制配置；
- 默认关闭：空注册表不产生任何出站请求；
- 凭据不落库：鉴权材料来自环境变量，剖面文件只存引用名（ADR-031）；
- 可撤销：删除或改名剖面即撤销，无残留账户状态。

若未来引入受管订阅端点或云端账户，须新 ADR 并补威胁模型；在此之前按“有意差异”登记，
不做一个无后端合同的假入口。

## 5. 失效条件与复审触发

- 新增第二条按 `base_url` 或模型名直接匹配的查找路径；
- 会话表持久化任何鉴权材料或订阅状态；
- 能力徽标从闭集改为自由字符串。

任一出现即本审计失效，须复审并更新本文与 T452 判据。

## 6. 复现命令

```text
cargo test --locked -p whcode-llm --lib capability
cargo test --locked -p whcode-app --lib model_catalogue
cargo test --locked -p whcode-bin --lib model_summary
```