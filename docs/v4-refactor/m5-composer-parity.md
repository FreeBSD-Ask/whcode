# Composer 对等（WHCode 适配，M5／FR-810 域）

- **状态**：部分实现（2026-12-14）。三端各有 composer，能力不完全相同；本文登记现状与差异。
- **上游依据**：ZCode `82a618d4` 的 `docs/v4-refactor/m5-composer-parity.md`。
- **关联**：`docs/ui/chat-file-attachments.md`、`docs/composer-model-thinking.md`。

## 1. 现有能力

| 能力 | GUI | Web | TUI |
|---|---|---|---|
| 提示词输入与发送 | 有 | 有 | 有 |
| 取消进行中的 turn | 有 | 有（取消请求） | 有（Esc） |
| 剖面／模型选择 | 有（目录驱动） | 有（目录驱动，失败回退自由输入） | 有（P 键／目录摘要） |
| 思考档位 | 有（声明顺序按钮组） | 有（声明顺序下拉） | 目录摘要附默认档位 |
| 计划模式切换 | 有 | 无 | 有 |
| 权限模式 | 有 | 无 | 有 |
| @ 文件候选 | 有 | 无 | 无 |
| 附件 | 无 | 无 | 无 |
| 编辑已发送消息 | 有（含重置文件） | 无 | 无 |
| 草稿 | 有（工作区持久） | 无 | 有（内存） |

## 2. 差异与理由

- 附件选择／上传在三端都未取得；分类与预览路由已就绪（见附件面文档）。
- Web 是浏览器产品，权限模式与计划模式属于本机管理面，按既有排除理由不提供。
- TUI 的 composer 以键盘为主，不显示模型按钮组；档位经目录摘要可见。

## 3. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 档位声明顺序 | `git grep -n 'thought_levels' crates/whcode-gui/src/lib.rs crates/whcode-web/frontend/chat.js` | 任一端自行排序即复审 |
| 编辑单一裁决 | `git grep -n 'can_edit_user_message' crates/` | 出现第二套规则即复审 |
| 附件上限 | `git grep -n 'MAX_ATTACHMENTS' crates/whcode-app/src/media.rs` | 变化即复审 |
