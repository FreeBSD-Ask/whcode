# Contract: CUI 命令行、退出码与 JSON 输出

**Feature**: [spec.md](../spec.md) | **Date**: 2026-10-20

**来源**：任务书 §8.1（CUI 命令草案与修订说明）、FR-205/602。

## 1. 命令树（接口草案）

```text
whcode
  session new|list|search|show|rename|archive|delete
  llm run --session ID --provider NAME --prompt TEXT [--model MODEL] [--max-tokens N] [--request-id ID] [--trace-level LEVEL]
  llm cancel --request ID
  llm compact --session ID --provider NAME [--model MODEL]
  llm side --session ID --objective TEXT
  status [--json]
  task list|show|retry|abort
  context budget --session ID [--budget N]
  spec status|next|validate|analyze|converge|force-advance
  events list|show|export --session ID [--after SEQ] [--format jsonl]
  db stats|check|purge --before TS|checkpoint [--threshold V] [--autocheckpoint V]|compact|archive --export PATH|restore --from PATH --yes|explain QUERY
  runtime list|status|enable|disable|install NAME
  webhook status
  webhook deliver [--dry-run|--yes]
  font install [--from DIR] [--dry-run]
  font status
  font uninstall [--dry-run]
  serve --web [--bind 127.0.0.1:PORT] [--tls builtin|external|off] [--token-file PATH]
  serve --ssh [--bind HOST:PORT]
  acp serve [--provider NAME]
  gui [--workspace DIR]
  doctor [--json]
```

**入口选择（2026-10-25 用户指令）**：无子命令时，Windows 默认启动 GUI（等价 `gui`），
其他平台默认 TUI。`--gui`／`--cli`／`--tui` 为全局入口选择器，可与子命令同时出现
（`--cli doctor`）；同时给出两个不同选择器属用法错误，退出码 **2**。没有可用控制台
（CI、管道、重定向）时不启动界面，打印提示后退出码 **0**。`gui` 子命令继续可用。

实现时必须统一参数命名、退出码、错误 JSON 与 `--json` 语义；破坏性命令需支持 dry-run 或确认机制（§8.1）。

**全局旗标**（可放在子命令之前或之后）：

| 旗标 | 语义 |
|---|---|
| `--json` | 统一信封输出（`schema_version` + `data`；§3） |
| `--workspace DIR` | 工作区目录（定位 `<workspace>/whcode.duckdb`） |
| `--lang LOCALE` | 界面文本语言（如 `zh-CN`、`en`），显式覆盖 `LANG`／`LC_ALL`（FR-615）；取值限 ASCII 字母数字与 `-`／`_`、长度 1—32，非法值退出码 **2** |

**帮助文本语言（2026-11-07 收口，FR-615）**：命令与参数说明来自文本目录（键
`cli.<子命令路径>.<参数长名>`，如 `cli.session.new.title`），由
`whcode_cui::cli::apply_i18n` 在构造 clap 命令树时注入。`--help` 的输出发生在解析
内部，因此 `--lang` 先经预扫描（`prescan_lang`）确定语言，帮助与后续命令输出同源。
键缺失时保留 derive 原文——不注入键名、不伪造文本。**已知局限**：clap 的框架词
（`Usage:`／`Commands:`／`Options:`／`Print help`）是上游静态串，无本地化钩子，
始终为英文；正文（全部命令与参数说明）随语言切换。上游若提供本地化 API，本条即
失效并收编。


四端对等接线说明（FR-619—623、ADR-032）：

- `context budget` 输出与 `whcode_app::load_context` 同源：JSON 含 `schema_version`、预算、
  来源、截断原因与游标（FR-105／108）。
- `runtime list` 输出与 Web `/api/runtimes` 同形（`schema_version`、`wired`、`runtimes`，
  状态名不翻译）。`runtime status|enable|disable|install` 随 T395 交付（FR-701—710）：
  `status` 读声明＋本机探测＋持久化状态；`enable`／`disable` 写 `runtime_state` 并审计；
  `install` 只接受本地 payload（`--version --hash --payload`），哈希比对通过才登记，
  不做网络下载（ADR-089 已知限制）。`js` 与 `bsdshell` 的结构化拒绝理由随错误 details
  返回。TUI／GUI 按 `six_view_scope` 排除（ADR-089 §C），不因命令面可用而宣称可管理。
- `spec next|validate|analyze|converge|force-advance` 随 T394 交付（FR-301—314）：
  `next`／`force-advance` 走同一状态机与审计（后者 `--reason` 必填）；`validate`
  `/`analyze`／`converge` 只读计算，需 `--workspace` 定位 `specs/` 产物；门禁输入
  由产物显式提供，不从库内状态推断（FR-313）。GUI 写面 `next`／`force-advance` 保持
  `gui_read_only_v1` 排除；只读面 `validate`／`analyze`／`converge` 经 ADR-091 翻转
  （`v`／`z`／`o` 键显示摘要）。
- `webhook status`／`webhook deliver`（P6.4／FR-788／ADR-079）：配置来自
  `<workspace>/.whcode/webhooks.json`（显式 opt-in；未配置＝零端点＝零请求，`status` 明确
  输出 `configured: false`，`deliver` 计划 0 条）。`status` 输出端点计数、三态计数
  （`claimed`／`delivered`／`failed`）与最近 20 条投递记录；`deliver` 默认 dry-run
  （`planned` 条数，不认领、不发送），`--yes` 执行并把结果记为 `attempted`／`delivered`／
  `retryable_failures`／`permanent_failures`／`skipped`。幂等键 `<endpoint>:<event_id>` 落在
  `webhook_deliveries`，重复执行不重复投递；凭据只以环境变量名出现在配置里，取值不进入
  输出与事件。配置非法（明文非回环、未知事件类型、端点重名、上限越界）即显式失败，
  不降级成“未配置”。
- `llm run`／`llm cancel`（T167）经 `whcode_app::llm` 执行：剖面文件来自环境变量
  `WHCODE_LLM_PROFILES`（仓库外 JSON），凭据由剖面 `auth` 声明为环境变量或仓库外文件，
  值不进入输出与事件；`--provider` 必须显式给出（无剖面即无请求）。`llm run` 输出含
  `schema_version`、`request_id`、`chunks`、`text`、`finish_reason`、`completed`、
  `truncated`、`integrity_gaps`、`usage`、`events`、`transport`；`llm cancel` 输出
  `request_id`、`state`、`effective`（`before_next_chunk`）。退出码：权限 10、
  会话／请求不存在 60、配置或凭据缺失 50、未知追踪级别 80。真实 HTTP 传输未交付前
  （T163），装配路径返回 50 并说明待接线点，不伪造成功。
- `llm compact`／`llm side`（z.A.001／FR-810；4.2.0 `compact`／`side` 意图）复用四端同一
  应用原语：`llm compact --session ID --provider NAME [--model MODEL]` 调
  `whcode_app::compaction::compact_now`（三事件 `manual=true`；摘要成功即采用，摘要失败回退
  结构折叠，无可折叠中段显式 `invalid_state`，不伪造成功）；输出 `session`、`request_id`、
  `applied`、`summary`、`folded`、`provider`、`model`。`llm side --session ID --objective TEXT`
  调 `whcode_app::session::new_side_session`（父链落迁移 v51 `sessions.parent_session_id`，
  选区正文作为副会话首条用户消息）；输出 `session_id`、`parent_session_id`、`title`。
  未知父会话 60（`not_found`）；未注入剖面／凭据缺失 50。
- 保留命令（`spec next|validate|analyze|converge|force-advance`、`events show` 等应用层或
  前端接线未交付项）统一返回 `not_supported` 信封：退出码 **55**，`details` 含
  `surface_id`、`state`（reserved／excluded）与 `milestone` 或 `reason_code`（FR-620、
  ADR-032）；不静默成功、不伪装成 404 语义（`not_found` 仍留给未登记路由）。
`gui` 为装配根入口（与 `serve` 同层）：只读六视图，非交互、无 stdout 协议，退出码 0/1（FR-711）。
`gui` 的按键：`1`—`6` 切视图、`j`/`k` 上下选择会话、`r` 刷新、`t` 循环四套主题（不重启，FR-713）、
`q`／`Esc` 退出。
`font` 为本机资源命令（不触库、不经过会话授权）：把内置 OFL 字体安装到用户级字体目录并写
HKCU 注册（显式、可逆，`uninstall` 撤销）；`install` 输出 Windows Terminal 配置片段供用户自行
粘贴，**不自动改写用户终端配置**（FR-717、ADR-028）；终端字形由终端模拟器控制，程序不声称
可强制更换。
`serve --web` 的 `--tls` 取 `builtin`（默认，工作区自签证书）、`external`（用户 PEM 证书链与
未加密私钥）或 `off`（明文 HTTP，ADR-023 现状）；优先级为命令行 `--tls` > 工作区证书设置 >
默认 `builtin`，入站变更在重启后生效，`off` 不被静默改回；默认档位证书无法生成或加载时拒绝
启动并列出 `--tls off` 与文件路径，不静默降级明文。`--token-file PATH` 仍是局域网监听的强制
认证来源，TLS 不替代认证（FR-606 修订、FR-626、ADR-040）。证书的编辑与状态查询只在 Web
设置面提供，CUI 不提供写命令（理由码 `web_settings_only`，FR-627）。

## 2. 修订约束（不得回退）

1. `db vacuum` 不作为通用空间回收承诺：可提供与 DuckDB 原生命令一致的子命令，但必须提示其语义与局限；用户关心的磁盘压缩能力命名为 `db compact`（FR-510、R-09）
2. 数据库命令不接受任意未受控 SQL 作为默认公开 API；`db explain` 只运行只读查询或内部预定义模板，并实施超时与输出限制
3. `spec force-advance` 必须要求 `--reason`，且只用于明确列出的门禁；不得绕过完整性或安全约束而不留下审计（FR-312）

### 退出码表（稳定契约，含 55）

| 退出码 | 语义 |
|---|---|
| 0 | 成功 |
| 2 | 用法／参数错误（clap 解析失败） |
| 10 | `permission_denied` |
| 20 | `gate_failed` |
| 30 | `runtime_unavailable` |
| 40 | `backpressure` |
| 50 | `invalid_state` |
| 55 | `not_supported`——已登记但该端不提供（预留或已登记排除），`retryable=false`（FR-620、ADR-032） |
| 60 | `not_found`（未登记路由／实体不存在） |
| 70 | `io_error` |
| 80 | `parse_error` |
| 90 | `timeout` |
| 99 | `internal` |

55 为 ensure-frontend-parity 变更新增：稳定码，介于 50（状态异常）与 60（不存在）之间——
“已登记但该端不提供”在语义上介于两者之间。CUI 保留命令退出码由 50 改为 55 属 BREAKING
行为变更，CHANGELOG 须标注并附脚本迁移说明（按 55 判“端未提供”，按 404 判“路由不存在”）；
码表同步 `docs/guides/cui-manual.md`。

## 3. 输出契约

- 所有 JSON 输出必须包含 `schema_version`
- 错误对象必须包含 `code`、`message`、`retryable`、`details`
- 退出码必须稳定且文档化；非交互路径必须可供脚本使用（ADR-009）
- `events export` 必须在导出中注明脱敏策略（FR-205）；`--format jsonl` 输出逐行事件，与事件 schema 一致
- 命令输出字段变更视为 schema 变更，须做版本兼容审查（§15 PR 清单）

## 4. 非交互与脚本化要求

| 能力 | 要求 |
|---|---|
| 会话/任务查询 | `--json` 提供稳定结构，不依赖终端宽度或颜色 |
| 事件导出 | `--after SEQ` 游标增量导出，断线流程可脚本化 |
| 维护命令 | 全部支持 dry-run 预览；输出清理前后空间统计 |
| 自检 | `doctor --json` 输出环境、平台、运行时、沙箱强度（`sandbox` 块，三档
  `none`／`partial`／`full`，含 `controls`／`gaps`；判定失败时给 `sandbox_error`）与
  schema 版本 |
| 门禁 | `spec analyze/validate` 以退出码区分通过/失败，失败时列出未通过项 |

## 5. 验证点

- 契约测试：每个命令的 `--json` 输出对 `schema_version` 与错误对象字段做断言
- 破坏性命令：dry-run 输出与实际执行前的确认语义一致
- 与 TUI/Web 一致性：同命令在三端最终状态、权限与错误码一致（V-109）
