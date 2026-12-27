# 会话生命周期

**状态**：已实现 | **来源**：001 `specs/001-whcode-harness/spec.md`、`whcode-app` 命令、ADR 相关决策

## 目标与范围

- 管理一个会话从创建到删除的完整生命周期：新建、改名、设置工作目录、置顶、归档、读取标记、
  草稿、分叉、回溯、搜索、恢复、计划设置、权限模式设置。
- 非目标：跨设备同步、云端托管、会话内容导出格式的锁定（退出权由 001 约束，不在本文件展开）。

## 状态机与口径

会话的核心状态由领域层定义；生命周期命令经 `whcode-app` 编排，写入经 `whcode-store` 持久化。

- **命令入口**：`crates/whcode-app/src/commands.rs` 中的 `SessionNew`、`SessionRename`、`SessionSetCwd`、
  `SessionArchive`、`SessionPin`、`SessionReadMark`、`SessionDraft*`、`SessionDelete`、`SessionFork`、
  `SessionRewind`、`SessionSearch`、`SessionRestore`、`SessionPlanSet`、`SessionPermissionModeSet`。
- **破坏性动作先预览后确认**：归档（`SessionArchive`）与删除（`SessionDelete`）先产出预览，
  用户确认后才执行；删除与恢复是可逆性的关键分界。
- **不变量**：会话事件可追踪、可重放；归档不删除内容，删除为显式动作且需确认；分叉与回溯以事件游标
  为锚点，保证可追溯。
- **失败模式**：前置缺失（会话不存在、工作目录不可用）时返回可操作错误，不静默成功；未知态显式标注。

## 验收场景

1. **新建**：给定空会话集，新建会话后会话列表出现该会话，事件流有创建事件。
2. **归档需确认**：未确认的归档请求不改变会话可见性；确认后归档生效，内容仍可恢复。
3. **删除需确认**：未确认的删除不落库；确认后会话从列表移除，关联数据按契约处理。
4. **分叉／回溯**：从指定事件游标分叉产出新会话；回溯后事件游标连续，不丢不重。
5. **置顶与读取标记**：置顶与读取标记幂等，重复设置不产生副作用。

## 回退

- 归档／删除的误操作经恢复路径（`SessionRestore`）还原；分叉与回溯以事件游标为锚，可回到原会话。
- 生命周期命令均为应用服务层编排，前端仅经 `whcode-app` 调用；出问题时前端不绕过服务直接写库。

## 证据锚点

- 命令定义：`crates/whcode-app/src/commands.rs`（会话命令族）。
- 领域事件：`crates/whcode-domain/src/event.rs`（`EventKind`）。
- 存储：`crates/whcode-store`（唯一 DuckDB 写者）。
- 门禁：`cargo test -p whcode-tests --test layering`（前端不触库）。
