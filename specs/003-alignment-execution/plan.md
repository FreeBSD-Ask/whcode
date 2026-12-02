# 执行计划：剩余对齐任务分组（003-alignment-execution）

- **依据**：ADR-110、`taskbook.md`、`specs/001-whcode-harness/plan.md`
- **执行模型**：四个并行组（G1—G4）＋一个不并行收尾组（G5）
- **账本**：主账本为 `specs/001-whcode-harness/tasks.md`／`checklist.md`；本文件只定编排。

## 1. 并行模型

```text
            ┌─ G1 投影事实源 ─────────────┐
            ├─ G2 工作台组织态与分屏 ────┤
  并行窗口  │                             ├─> 合并窗口 ─> G5 收尾（不并行）
            ├─ G3 设置与预览 ───────────┤
            └─ G4 能力面与并发 ─────────┘
```

- G1—G4 各自独立提交与自测；合并窗口只做冲突消解与集成修复。
- G5 在四组合入后启动；启动后进入冻结，不再接受功能变更。
- 每组一个会话；协调者负责编号、ADR 号、冲突裁决与合并顺序。

## 2. 文件所有权矩阵

| 面 | G1 | G2 | G3 | G4 | G5 |
|---|---|---|---|---|---|
| `crates/whcode-web/frontend/*` | 主 | 只读 | 只读 | 只读 | 复核 |
| `crates/whcode-web/src/api.rs`／`surface_map.rs` | 投影路由追加 | Web 写面追加 | 预览路由追加 | 能力路由追加 | 复核 |
| `crates/whcode-app/src/projection.rs` | 只读（冻结） | 只读 | 只读 | 只读 | 复核 |
| `crates/whcode-store/migrations/*` | 只读 | 0020—0029 | 0030—0039 | 0040—0049 | 复核 |
| `crates/whcode-app/src/session.rs`／`commands.rs` | 只读 | 主 | 只读 | 追加变体 | 复核 |
| `crates/whcode-app/src/panels.rs` | 只读 | 只读 | 主 | 追加 | 复核 |
| `crates/whcode-gui/src/lib.rs` | 只读 | 工作台／侧栏 | 设置／预览 | 能力面板追加 | 复核 |
| `crates/whcode-domain/src/i18n/*` | 只追加 | 追加 `gui.workspace.*` | 追加 `gui.settings.*` | 追加 `gui.capability.*` | 复核 |
| `specs/001-whcode-harness/*` | 追加本组进度 | 追加 | 追加 | 追加 | 对账 |
| `Cargo.toml`／新依赖 | 不动 | 先 ADR | 先 ADR | 先 ADR | 复核 |

“只追加”指不重排既有条目、不删除他人键值；冲突按合入顺序保留先者，后者改名。

## 3. 接口冻结与扩展点

- **冻结**：`ProjectionSnapshot`／`ProjectionDelta`／`ProjectionStore`／`ProjectionLog` 的
  既有字段与语义；`FrontendCommand` 既有变体；`ViewSource` 既有方法。
- **扩展点**：`FrontendCommand` 新增变体（G2）；`surface_map` 新增路由行（各组）；
  命令面板注册表新增动作（G3／G4）；i18n 新增键（按前缀）。
- **禁止**：跨组修改他人负责的模块语义；在 GUI 中引入 WebView／HTML（ADR-026）。

## 4. 迁移号分段

| 组 | 区间 | 用途 |
|---|---|---|
| G2 | 0020—0029 | 未读、草稿、任务组织态与索引 |
| G3 | 0030—0039 | 设置持久化、预览相关元数据 |
| G4 | 0040—0049 | 能力面（Goal／工作流／技能／自动化等）元数据 |

迁移只追加、不改历史 SQL；每组迁移需同批更新 `data-model.md` 与夹具清单。

## 5. 合并与门禁

1. 每组批次提交前：本组测试、`fmt`、`clippy -D warnings`、`docs-style`、
   `i18n-po --check`、账本进度行、CHANGELOG、矩阵四态。
2. 合并窗口：重跑 `cargo test --workspace`；冲突解法写入提交说明。
3. G5：全量门禁＋`traceability`／`counts`／`coherence end --strict`＋CI 回填；
   计数声明与实际一致后勾 Check 531。

## 6. 回退与风险

- **回退**：每组改动独立成批，可按批回退；迁移不可回退时以新增迁移修正，不改历史。
- **风险**：共享注册表冲突（缓解：只追加）、迁移号越界（缓解：分段与 CI 检查）、
  i18n 键冲突（缓解：前缀）、并行会话上下文漂移（缓解：账本进度行与 G5 对账）。
- **失效条件**：同批次共享文件冲突 ≥3 次、并行会话 >4、G5 因接口冲突失败；
  触发后按 ADR-110 §5 复审所有权或回到串行。

## 7. 证据落点

- 组级证据：提交记录、测试输出摘要、账本进度行、CHANGELOG、矩阵行。
- 收尾证据：全量门禁输出、CI run 链接或“阻塞”说明、`artifacts/` 下的测量与清理记录。
- 未取得项必须在账本与 `checklist.md` 中显式标注，不得以推断替代。
