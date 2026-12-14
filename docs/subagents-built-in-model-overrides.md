# 子代理内置模型覆盖（WHCode 适配，FR-840／T470）

- **状态**：已落主要面（2026-12-14）。三态互斥、默认规则、用户级持久化、CUI 与 GUI 设置面已接；
  事件镜像与运行态推送未取得。
- **上游依据**：ZCode `82a618d4` 的 `docs/subagents-built-in-model-overrides.md`。

## 1. 规则

- 内置子代理（`general-purpose`、`Explore`）各有三态，互斥：
  - **默认**：走内置规则；Coding Plan 且父模型为 GLM-5.4／GLM-5.3 时切同供应商
    GLM-5.3-Flash 并补声明列表最高档；Flash 不在目录时静默回退继承；
  - **跟随主模型**（`builtInModelInheritParent`）：使用父会话当前模型；
  - **指定模型**：固定 provider／model／可选档位；模型必须在目录、档位必须已声明，
    否则分别报 `ModelNotInCatalogue`／`ReasoningLevelMissing`。
- 非内置代理返回 `AgentNotBuiltin`。
- 持久化：用户级配置目录的 `subagent-models.json`（schema v1；`WHCODE_CONFIG_DIR` 可重定向）。
  版本／闭集／冲突／空值／超长显式拒绝；缺失＝全默认，损坏＝显式错误；原子写、读取 ≤64 KiB。
- 界面：CUI `subagent models [--reset]`；GUI 设置面板三态行、恢复默认与逐行编辑表单。
- 推送（ADR-127 §2.5）：每条设置携带完整三态，不做增量合并；冲突默认不覆盖，无离线队列。

## 2. 未取得

- 子代理事件镜像到父会话事件流；
- 运行态（parked／lost）在界面上的实时刷新；
- 跨设备推送通道。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 三态互斥 | `git grep -n 'set_inherit_parent' crates/whcode-app/src/subagent_model.rs` | 消失即复审 |
| 用户级存储 | `git grep -n 'subagent-models.json' crates/whcode-bin/src` | 改到工作区即复审 |
| Flash 规则 | `git grep -n 'GLM-5.3-Flash' crates/whcode-app/src/subagent_model.rs` | 消失即复审 |
