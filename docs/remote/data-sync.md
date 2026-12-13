# 远程数据同步：子代理模型覆盖的互斥与按条目推送（FR-840 延伸／T467 条目 10）

- **状态**：设计已落（2026-12-13）。本机三态互斥与持久化已实施（T470）；推送到远端设备的
  通道、冲突选择与同步总览未取得，登记待排期。
- **上游依据**：ZCode `82a618d4` 的 `docs/remote/data-sync.md`（按条目推送、冲突默认不覆盖、
  推送不删除远端独有条目）。WHCode 只实现 TB-17 条目 10 要求的最小面：子代理模型覆盖的
  互斥与随条目推送，不搬用上游的设备列表、迁移向导与六类配置同步。
- **非目标**：技能／MCP／插件／命令／钩子的同步；远端删除；离线合并算法；同步历史总览。

## 1. 互斥语义

子代理模型设置对每个内置代理（`general-purpose`、`Explore`）保持三态互斥：

| 状态 | 含义 | 与其它状态关系 |
|---|---|---|
| 默认（`Default`） | 走内置规则（含 Coding Plan 的 Flash 回退） | 清除跟随与指定 |
| 跟随主模型（`InheritParent`） | 使用父会话当前模型 | 与指定互斥 |
| 指定模型（`Explicit`） | 固定 provider／model／可选档位 | 与跟随互斥 |

`builtInModelInheritParent` 是“跟随”的线上字段名；它与具体模型覆盖（`provider`＋`model`＋
`thought`）不得同时出现。写入口径由 `BuiltinModelSettings::set_explicit`／
`set_inherit_parent`／`set_default` 保证：任一设置清除其余两态；持久化前 `to_settings`
再校验闭集、冲突、空值与长度（`PersistedBuiltinModels`，schema v1）。

## 2. 按条目推送

1. **推送单位**：每个内置代理一条完整三态（不是字段增量）；接收端按代理整体替换，避免
   “旧 follow 标记 + 新 model 字段”这类半更新。
2. **顺序**：按内置代理闭集固定顺序推送；同一条目的重复推送幂等。
3. **冲突**：远端内容与本机不同（远端较新或内容不同）时**默认不覆盖**；用户显式选择后才
   覆盖。判定输入是完整三态的比较，不比较 `updated_at` 之外的时间戳（时间戳只用于展示）。
4. **失败**：推送失败不改本机设置，不回滚已成功的条目；不建离线队列（ADR-127 §2.5），
   下次推送发送当前完整状态。
5. **凭据**：推送内容只含 provider 名、model 名与档位名，不含 API Key、端点或任何派生值；
   凭据由各端的用户级配置提供。

## 3. 本机落点

| 面 | 当前状态 | 证据 |
|---|---|---|
| 三态互斥 | 已实施 | `whcode-app::subagent_model::BuiltinModelSettings`，6 项测试 |
| 用户级持久化 | 已实施 | `whcode-bin::subagent_models`（`subagent-models.json`，schema v1，原子写） |
| CUI 列出与恢复默认 | 已实施 | `subagent models [--reset]`（面 `subagent.models`） |
| GUI 设置面板 | 已实施 | 三态行、逐行切换、指定模型表单（T470 续） |
| 推送通道与冲突选择 | 未取得 | 远端设备通道未接线；无同步总览 |
| 同步历史 | 未取得 | 不建本地历史表（避免第二事实源） |

## 4. 失败与边界

- 无远端通道时，设置只写本机；界面必须显示“仅本机”，不得显示“已同步”。
- 推送长度上限与本地一致（每条 provider／model／档位 ≤ 既有校验上限）；整体帧有界，
  不得因条目数增长而无界累积。
- 接收端校验失败（未知代理、冲突字段、超长）整条拒绝并回报原因，不部分应用。
- 删除远端独有条目永不由推送触发。

## 5. 复审触发

- 上游 `docs/remote/data-sync.md` 出现新提交：
  `git -C local/zcode-src log --oneline -- docs/remote/data-sync.md`。
- 三态字段名变更：`git grep -n 'builtInModelInheritParent' crates/whcode-app/src/subagent_model.rs`
  与本文同时修订。
- 推送通道接线后：§3 的“未取得”行必须改为证据路径并同步任务与 Check。