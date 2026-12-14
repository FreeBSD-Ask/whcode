# 四端对等基线（受校验产物，FR-619—621、ADR-032）

> 对等判据为业务能力、权限检查、状态迁移、错误语义与可审计性五维；视觉、交互形态、
> 视图数量、按键与布局**不**作为对等判据（ADR-009、ADR-032）。新能力必须在同一 PR 内
> 定义 API、CLI 行为、权限与测试（FR-610）。

**单一事实源**：`whcode-app::surface::SURFACES` 是能力面的唯一定义；本表是它的**受校验
产物**——行序与登记顺序一致，任一行手工改动（状态符号、理由码、里程碑）都会使
`tests/contract/test_frontend_parity.rs` 失败（FR-619—621、D-17）。

**四态**（一律写文字，不使用符号）：已实现＝本端有真实前端锚点（见登记表）；部分＝已排除
（理由码见“依据／理由”列）；预留＝未排期（里程碑见“依据／理由”列）；不提供＝本端不适用
（依据见登记表条目注释）。

**最后更新**：2026-12-15（T465 增量：新增 `workspace.git.stage`／`workspace.git.commit` 两行——暂存为可逆写面，提交为确认写面；CUI／TUI／GUI／Web 四端均为已实现，路径与说明经应用层校验、审计先于执行、提交说明只记长度）。历史：2026-12-14（T466 增量：新增 `worktree.add` 一行——CUI `session worktree-add` 默认预览、`--yes` 执行并审计，目录名单分量、目标已存在拒绝；其余三端按 cli_local_admin 排除）。历史：2026-12-14（T474 增量：`session.share` 的 GUI 翻转为已实现——预检→确认两段式，导出到工作区内相对路径且不覆盖；TUI/Web 仍按 cli_local_admin 排除）。历史：2026-12-13（T467 增量：新增 `remote.projects` 一行——用户级配置目录的远程项目注册表只读列举，CUI `remote projects`，其余三端按 cli_local_admin 排除；ADR-127）。历史：2026-12-13（T470 增量：新增 `subagent.models` 一行——用户级配置目录的子代理模型三态，CUI `subagent models [--reset]` 与 GUI 设置面板只读＋恢复默认；TUI/Web 按 cli_local_admin 排除）。历史：2026-12-11（T466 增量：新增 `worktree.list`／`worktree.remove` 两行——CUI 经 gitbash 运行时列出并删除受管 worktree，删除默认预览、审计先行、`workspace.manage` 能力，其余三端按 cli_local_admin 排除）。历史：2026-12-08（安全审计收口：补 `trust.grant`／`trust.revoke`／`trust.status` 三行，与 ADR-125 登记表同步）。历史：2026-12-05（G5 补遗：补 `hook.list`／`hook.trust`／`hook.revoke`／`automation.list` 四行，与 G4 登记表同步）。历史：2026-11-21（ADR-092／FR-800 批 3：`rules.write`／`events.export`／证书两面 GUI 翻转为“已实现”——证书读面不含私钥、写面降档确认＋审计同源，私钥上传保持 Web-only（如实登记）；`events.export` 以有界文本＋手动保存替代原生保存对话框。批 2：runtime 六面 GUI 翻转＋新增 `view.runtime`，第 11 视图按需读取（probe=false），install 仅本地哈希不联网。批 1：`view.changes` 正名为显式刷新，`spec.next`／`spec.force-advance` 入写面白名单。判定报告 `artifacts/gui-web-parity-assessment-2026-11-21.md`）。历史：2026-11-21（ADR-091／FR-799：4 个 Read 面 events.show／spec.validate／spec.analyze／spec.converge 的 GUI 状态由“部分”翻转为“已实现”——原 GUI 写命令排除理由码的适用范围收窄为 Write／Destructive；GUI 交互见 `crates/whcode-gui/src/lib.rs`）。历史：2026-11-15（P6.4：新增 `webhook.status`／`webhook.deliver`——出站幂等投递的 CUI 命令面，其余三端不适用；FR-788／ADR-079）。历史：2026-11-15（T340—T342：新增 `view.ledger`——台账视图，待办／交付物／发现三节只读聚合，TUI 与 GUI 已实现；T347 补齐 Web 的 `GET /api/ledger`；FR-787）。历史：2026-11-14（T294：新增 `sdk.serve`——出进程 stdio JSON-RPC 机器面，CUI 已实现、其余三端不适用；ADR-071/FR-778）。历史：2026-11-06（T252：主题层扩展为六套——whcode-day/whcode-night 新增并冻结，
默认主题切 `whcode-night`，用户批准；ADR-057/FR-739/FR-740）。历史：2026-11-17（用户指令：zcode 系全部改为 whcode 前缀——主题更名 whcode-day/night、工作区配置 `.zcode/*` 更名 `.whcode/*`，冻结色值不变）。历史：2026-10-26（T167 收口：
`llm.run`／`llm.cancel` 的 TUI 翻转为已实现——`L`／`C` 键位，剖面名→提示词两步输入，
经 `llm_provider::TuiLlmExecutor` 真实编排；三端 CUI／TUI／Web 均 `Implemented`；
T190：新增证书库设置两行）。
依据：`specs/001-whcode-harness/contracts/app-service.md` §2、`crates/whcode-bin/src/cui_dispatch.rs`、
`crates/whcode-app/src/surface.rs`、`crates/whcode-bin/src/llm_provider.rs`。

| SurfaceId | 类别 | 效果 | CUI | TUI | GUI | Web | 依据／理由 |
|---|---|---|---|---|---|---|---|
| `session.new` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-101；ADR-056 |
| `session.list` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-101 |
| `session.search` | Command | Read | 已实现 | 不提供 | 已实现 | 已实现 | P3.3／ADR-076；TUI 侧栏检索语义属 GUI/Web（不提供）；GUI 侧栏内容检索（T319） |
| `session.show` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-101 |
| `session.rename` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-101；ADR-056 |
| `session.archive` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-101；ADR-056 |
| `session.delete` | Command | Destructive | 已实现 | 已实现 | 已实现 | 已实现 | FR-101／509；ADR-056 |
| `session.switch` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-102；ADR-089 T390—T393；T392/T393 选择即有界加载 |
| `task.list` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-103／104 |
| `task.overview` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-103／104 |
| `task.show` | Command | Read | 已实现 | 部分 | 部分 | 部分 | FR-103／104；部分 view_summary_only |
| `task.retry` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-401／408；ADR-056 |
| `task.abort` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-401／408；ADR-056 |
| `context.budget` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-105／108 |
| `events.list` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-202 |
| `events.export` | Command | Write | 已实现 | 部分 | 已实现 | 已实现 | FR-205／800；部分 command_output_only（TUI）；GUI 经 ADR-092 批 3 有界文本呈现＋手动保存 |
| `events.show` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-202、FR-799；ADR-089 T390/T391/T392；GUI 经 ADR-091 翻转 |
| `spec.status` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-301—314 |
| `spec.next` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-301—314、FR-800；T394 三端接线；GUI 经 ADR-092 翻转（OpMode::SpecNext） |
| `spec.validate` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-301—314、FR-799；T394 三端接线；GUI 经 ADR-091 翻转 |
| `spec.analyze` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-301—314、FR-799；T394 三端接线；GUI 经 ADR-091 翻转 |
| `spec.converge` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-301—314、FR-799；T394 接线（converge 只读计算）；GUI 经 ADR-091 翻转 |
| `spec.force-advance` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-301—314、FR-800；T394 三端接线；GUI 经 ADR-092 翻转（reason 必填＋审计） |
| `db.purge` | Command | Destructive | 已实现 | 已实现 | 已实现 | 已实现 | FR-507—510；ADR-056 |
| `db.stats` | Command | Read | 已实现 | 部分 | 部分 | 部分 | FR-507—510；部分 cli_local_admin |
| `db.check` | Command | Read | 已实现 | 部分 | 部分 | 部分 | FR-507—510；部分 cli_local_admin |
| `db.compact` | Command | Destructive | 已实现 | 部分 | 部分 | 部分 | FR-507—510；部分 cli_local_admin |
| `db.archive` | Command | Write | 已实现 | 部分 | 部分 | 部分 | FR-507—510；部分 cli_local_admin |
| `db.restore` | Command | Destructive | 已实现 | 部分 | 部分 | 部分 | FR-507—510；部分 cli_local_admin |
| `db.checkpoint` | Command | Write | 已实现 | 部分 | 部分 | 部分 | FR-507—510；部分 cli_local_admin |
| `db.explain` | Command | Read | 已实现 | 部分 | 部分 | 部分 | FR-507—510；部分 cli_local_admin |
| `webhook.status` | Command | Read | 已实现 | 部分 | 部分 | 部分 | FR-788；部分 cli_local_admin |
| `webhook.deliver` | Command | Write | 已实现 | 部分 | 部分 | 部分 | FR-788；部分 cli_local_admin（dry-run→`--yes`，ADR-079） |
| `runtime.list` | Command | Read | 已实现 | 部分 | 已实现 | 已实现 | FR-701—710、FR-800；部分 six_view_scope（TUI）；GUI 第 11 视图按需读取 |
| `runtime.status` | Command | Read | 已实现 | 部分 | 已实现 | 已实现 | FR-701—710、FR-800；T395 CUI/Web 接线；部分 six_view_scope（TUI）；GUI probe=false |
| `runtime.enable` | Command | Write | 已实现 | 部分 | 已实现 | 已实现 | FR-701—710、FR-800；T395 CUI/Web 接线；部分 six_view_scope（TUI）；GUI 经 ADR-092 批 2 |
| `runtime.disable` | Command | Write | 已实现 | 部分 | 已实现 | 已实现 | FR-701—710、FR-800；T395 CUI/Web 接线；部分 six_view_scope（TUI）；GUI 经 ADR-092 批 2 |
| `runtime.install` | Command | Write | 已实现 | 部分 | 已实现 | 已实现 | FR-701—710、FR-800；T395 CUI/Web 接线（本地 payload 哈希比对）；部分 six_view_scope（TUI）；GUI 不联网 |
| `llm.run` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-201—208；T167 接线（CUI／Web／TUI 三端，TUI 剖面→提示词两步输入）；ADR-056 |
| `sdk.serve` | Command | Write | 已实现 | 不提供 | 不提供 | 不提供 | FR-778；T294（出进程 stdio JSON-RPC，机器面——TUI/GUI/Web 交互面不承载）；ADR-071 |
| `acp.serve` | Command | Write | 已实现 | 不提供 | 不提供 | 不提供 | FR-789；T348（ACP automation-only，审批 fail-closed——request_permission 永不发出）；ADR-081 |
| `llm.cancel` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-201—208；T167 接线（CUI／Web／TUI 三端）；ADR-056 |
| `llm.models` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-773／ADR-031 修订 2026-11-13；部分 cui_command_surface；T392 M 键、T393 GUI 模型按钮 |
| `theme.switch` | Command | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-612／713／625；部分 cui_no_theme |
| `locale` | Command | Read | 已实现 | 已实现 | 已实现 | 已实现 | FR-615／625 |
| `settings.cert.read` | View | Read | 部分 | 部分 | 已实现 | 已实现 | FR-626／627、FR-800、ADR-040 决策 4 修订；部分 web_settings_only（CUI／TUI）；GUI 高级面板按需读状态，不含私钥 |
| `settings.cert.write` | Command | Destructive | 部分 | 部分 | 已实现 | 已实现 | FR-626／627、FR-800、ADR-040 决策 4 修订；部分 web_settings_only（CUI／TUI）；GUI 经门面写（降档确认＋审计，私钥上传不在 GUI 提供） |
| `font.install` | Command | Write | 已实现 | 部分 | 部分 | 部分 | FR-717；部分 cli_local_admin |
| `font.status` | Command | Read | 已实现 | 部分 | 部分 | 部分 | FR-717；部分 cli_local_admin |
| `font.uninstall` | Command | Destructive | 已实现 | 部分 | 部分 | 部分 | FR-717；部分 cli_local_admin |
| `serve` | Command | Write | 已实现 | 部分 | 部分 | 部分 | FR-603／607；部分 cli_local_admin |
| `doctor` | Command | Read | 已实现 | 部分 | 部分 | 部分 | §10；部分 cli_local_admin |
| `mcp.trust` | Command | Write | 已实现 | 部分 | 部分 | 部分 | ADR-104／CWE-829；部分 cli_local_admin |
| `mcp.untrust` | Command | Write | 已实现 | 部分 | 部分 | 部分 | ADR-104／CWE-829；部分 cli_local_admin |
| `mcp.status` | Command | Read | 已实现 | 部分 | 部分 | 部分 | ADR-104／CWE-829；部分 cli_local_admin |
| `trust.grant` | Command | Write | 已实现 | 部分 | 部分 | 部分 | ADR-125／CWE-829；部分 cli_local_admin |
| `trust.revoke` | Command | Write | 已实现 | 部分 | 部分 | 部分 | ADR-125／CWE-829；部分 cli_local_admin |
| `trust.status` | Command | Read | 已实现 | 部分 | 部分 | 部分 | ADR-125／CWE-829；部分 cli_local_admin |
| `hook.list` | Command | Read | 已实现 | 部分 | 部分 | 部分 | T449／FR-820／ADR-114；部分 cli_local_admin |
| `hook.trust` | Command | Write | 已实现 | 部分 | 部分 | 部分 | T449／FR-820／ADR-114；部分 cli_local_admin |
| `hook.revoke` | Command | Write | 已实现 | 部分 | 部分 | 部分 | T449／FR-820／ADR-114；部分 cli_local_admin |
| `hook.run` | Command | Write | 已实现 | 部分 | 部分 | 部分 | T449／FR-820／ADR-120；部分 cli_local_admin（手动触发；turn 级自动分派接线为未排期缺口） |
| `automation.list` | Command | Read | 已实现 | 部分 | 部分 | 已实现 | T450／FR-821／ADR-106；部分 cli_local_admin；Web 只读端点 GET /api/automation |
| `subagent.models` | Command | Read | 已实现 | 部分 | 已实现 | 部分 | T470／FR-840；用户级配置目录（工作区之外，ADR-125 同类），CUI `subagent models [--reset]` 与 GUI 设置面板三态只读＋恢复默认；TUI/Web 按 cli_local_admin 排除 |
| `remote.projects` | Command | Read | 已实现 | 部分 | 部分 | 部分 | T467／FR-837／ADR-127；用户级配置目录的远程项目注册表只读列举（CUI `remote projects`），不打开数据库、不连接远端；项目行 UI 与 SSH／Server 通道接线待后续批次，其余三端按 cli_local_admin 排除 |
| `bench` | Command | Read | 已实现 | 部分 | 部分 | 部分 | NFR-210；部分 cli_local_admin |
| `app.quit` | Command | Read | 不提供 | 已实现 | 已实现 | 不提供 | FR-601；— 非命令面形态 |
| `ssh.transport` | Command | Read | 不提供 | 不提供 | 不提供 | 不提供 | FR-607／608；— transport_specific |
| `view.sessions` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-601／622；部分 cui_command_surface |
| `view.tasks` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-601／622；部分 cui_command_surface |
| `view.context` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-601／622；部分 cui_command_surface |
| `view.events` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-601／622；部分 cui_command_surface |
| `view.spec` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-601／622；部分 cui_command_surface |
| `view.diff` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-601／622；部分 cui_command_surface |
| `view.preview` | View | Read | 部分 | 部分 | 已实现 | 已实现 | FR-817；cui_command_surface／six_view_scope |
| `view.chat` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-711；部分 cui_command_surface（Web 经 llm API） |
| `view.ledger` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-787；部分 cui_command_surface（Web 经 `GET /api/ledger`，T347） |
| `view.checkpoints` | View | Read | 部分 | 部分 | 已实现 | 已实现 | FR-748；部分 cui_command_surface／six_view_scope |
| `view.changes` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-605／624、FR-800；部分 cui_request_only；GUI 经 ADR-092 正名为显式刷新（GuiAction::Refresh） |
| `settings.subagents` | View | Read | 部分 | 部分 | 已实现 | 已实现 | FR-749；部分 cui_command_surface／six_view_scope |
| `settings.skills` | View | Read | 部分 | 部分 | 已实现 | 已实现 | FR-750；部分 cui_command_surface／six_view_scope |
| `settings.mcp` | View | Read | 部分 | 部分 | 已实现 | 已实现 | FR-750；部分 cui_command_surface／six_view_scope |
| `settings.rules.read` | View | Read | 部分 | 部分 | 已实现 | 已实现 | FR-751；部分 cui_command_surface／six_view_scope |
| `settings.rules.write` | Command | Write | 部分 | 部分 | 已实现 | 已实现 | FR-751／800；部分 cli_local_admin（CUI／TUI）；GUI 经 ADR-092 批 3 高级面板写入，审计同源 |
| `settings.rules.revoke` | Command | Write | 部分 | 部分 | 已实现 | 已实现 | FR-751；部分 cli_local_admin |
| `session.share` | Command | Read | 已实现 | 部分 | 已实现 | 已实现 | FR-752；本机脱敏导出，TUI 按 cli_local_admin 排除；CUI／GUI／Web 均为预检→令牌导出两段式（T474），导出到工作区内相对路径且不覆盖 |
| `session.fork` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-769／ADR-065；T391 Web、T392 TUI、T393 GUI OpMode（ADR-056 批 4 白名单） |
| `session.rewind` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-775／ADR-068；T392 TUI 键位、T393 GUI OpMode |
| `session.restore` | Command | Destructive | 已实现 | 已实现 | 已实现 | 已实现 | FR-776／ADR-068；T391 Web／T392 TUI／T393 GUI 预览→确认 |
| `view.preimages` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-776／ADR-068；部分 cui_command_surface；T392 键 9、T393 GUI 视图 |
| `session.plan` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | FR-774／ADR-067；T392 TUI on/off、T393 GUI OpMode |
| `session.permission_mode` | Command | Write | 已实现 | 已实现 | 部分 | 已实现 | T442／FR-813／ADR-064 修订；TUI K 键、Web `/api/permission-mode` 已接，GUI 按 cli_local_admin 排除 |
| `session.goal` | Command | Write | 已实现 | 部分 | 已实现 | 已实现 | FR-818；tui six_view_scope（TUI 目标面板未排期） |
| `view.deliverables` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-772／ADR-048 §7.2；部分 cui_command_surface；T392/T393 台账交付物节 |
| `view.coherence` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-795／ADR-085；部分 cui_command_surface；T392 键 0、T393 GUI 视图 |
| `view.runtime` | View | Read | 部分 | 已实现 | 已实现 | 已实现 | FR-800／ADR-092 批 2；部分 cui_command_surface；T406 第 11 视图，清单经 ViewSource 按需读取 |
| `worktree.list` | Command | Read | 已实现 | 部分 | 部分 | 部分 | T466／FR-836；CUI `session worktrees` 经 gitbash 执行 `git worktree list --porcelain` 并分类；其余三端按 cli_local_admin 排除，设置页待排期（T466） |
| `worktree.add` | Command | Write | 已实现 | 部分 | 部分 | 部分 | T466／FR-836；CUI `session worktree-add <name>` 默认预览、`--yes` 执行；审计先行（`worktree_add`）＋`workspace.manage` 能力，目标已存在与不安全名称拒绝；其余三端按 cli_local_admin 排除，设置页待排期（T466） |
| `worktree.remove` | Command | Destructive | 已实现 | 部分 | 部分 | 部分 | T466／FR-836；CUI `session worktree-remove` 默认预览、`--yes` 执行；审计先行（`worktree_remove`）＋`workspace.manage` 能力；其余三端按 cli_local_admin 排除，设置页待排期（T466） |
| `workspace.git.stage` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | T465／FR-835；CUI `session git-stage --path [--unstage]`，TUI `g`／`G` 路径输入，GUI 顶部 Git 浮层逐条暂存／取消暂存，Web `POST /api/workspace/git/stage`；路径经应用层校验（工作区相对、无控制字符、≤256 条）、审计先行（`git_stage`）＋`workspace.manage` 能力 |
| `workspace.git.commit` | Command | Write | 已实现 | 已实现 | 已实现 | 已实现 | T465／FR-835；CUI `session git-commit --message`（默认预览、`--yes` 执行），TUI `c` 输入说明后 `y` 确认，GUI 说明→确认两段式，Web `POST /api/workspace/git/commit`（缺 `confirm` 只预览）；审计只记说明长度（`git_commit`） |

**权限**：全部命令经 `whcode-app::authz` 统一判定（拒绝 `permission_denied` 不可重试，
FR-604）；四端不得自行推断权限。

**统一不可用语义**：登记为预留或排除的能力在该端被调用时返回结构化 `not_supported`
（`retryable = false`，`details` 含 `surface_id`、`state` 与 `milestone` 或 `reason_code`）；
CUI 退出码 **55**、Web **HTTP 501**；未登记路径仍为 404（ADR-032 决策 4）。

**实现现状摘要（2026-10-25）**：Web 读命令为会话列表、任务总览与活跃任务、事件列表、
状态快照、上下文、diff、运行时清单、i18n 与证书库状态／CA 下载／连通性校验；写命令经
`POST /api/sessions/*`、`/api/tasks/*`、`/api/purge`（预览默认 + 确认执行）与
`POST /api/certs/*`（档位、根证书、服务端证书；降档须确认、成功写 `tls_config_change` 审计）；
六套主题经 `data-theme` 运行时切换（whcode 系 2026-11-06 新增，FR-739）；
对话页 `/chat?session=…` 服务端直出历史尾部（T251，`GET /api/chat/tail` 经 `view.chat`
判权＝SessionRead；发送经 `/api/llm/run` 同步语义与 CUI/TUI 一致；无 JS 时历史完整
可读、表单由 chat.js 渐进增强；WS 逐块增量经 `/ws` 的 `llm.chunk`/`llm.loss` 帧消费，
按 `session` 归属后渲染——认证部署下浏览器无法给 WS 握手带 Bearer，自动回落同步重拉，
见 ADR-058 §3.3）；
无 JS 时首页服务端直出只读会话快照（HTML 转义、超限写明截断；仅本机回环未认证模式）。
`/settings/certs` 设置页已交付（服务端直出 + 原生 ESM `settings.js`，纳入前端预算）：
档位、根证书与服务端证书编辑、下载、重新生成与连通性校验均走 `/api/certs/*`；
无 JS 时页面显示只读状态摘要与证书库文件路径（HTML 转义）。
TUI 补写操作（`n`／`m`／`d`／`A`、`R`／`X`、`p`，破坏性命令先预览后确认）、`t` 主题循环
（FR-739 后六套，默认 `whcode-night`，2026-11-06 用户批准）
与 ≥1000 ms 低频游标检查（推进才重绘）。GUI 只读六视图，写命令登记 `GUI_READ_ONLY_V1`。
`llm.run`／`llm.cancel` 的 CUI（`cui_dispatch::llm_command`）、Web（`POST /api/llm/*`）
与 TUI（`L`／`C` 键位 → `llm_provider::TuiLlmExecutor`，剖面名→提示词两步输入，
会话取当前选中）已接线：权限、会话、剖面、凭据与取消在 `whcode_app::llm` 统一编排；
三端均为同步等待完成（同语义）；真实 HTTP 传输由
`whcode-llm::http::client` 承担（T163—T166），装配根按工作区出站信任装配，未启用
`http` feature 时返回结构化 `not_supported`，不伪造调用成功。
部署边界：仅回环或局域网（RFC1918，认证必填，ADR-023）。

**测试映射**：`tests/contract/test_frontend_parity.rs`（三向一致 + 矩阵逐行比对 + 负向篡改
自测 + 行为等价夹具）；CUI 视图测试（信封 schema_version + 脱敏注明）；
`test_json_envelope.rs`（T089）、`test_tui_cui_parity.rs`（T088）、
`test_web_security_defaults.rs`（T095）。

**历史说明**：本表此前为手工维护的“域／命令行”状态快照，曾出现同一文件头部称 Web 写命令
已接入而表格行仍标 禁止 的自相矛盾（存续数周未被评审发现）。该事实是 ADR-032 把矩阵改为
受校验产物的直接依据；手工矩阵不再保留，任何状态变更只改登记表并同 PR 重新生成本表。
