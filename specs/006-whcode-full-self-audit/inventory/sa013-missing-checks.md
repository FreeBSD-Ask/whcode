# SA-013 未完成 Check 收敛登记（2026-12-29）

**背景**：006 自审 SA-013 要求“missing 归零或带到期日”。经逐条复核，以下 13 条 Check 的
判据未全部满足，不得勾选、不得改判证据态（001 的 Check 517／518／529／555 与 004 独立账本的
ZC-017—ZC-025）。本登记为其统一到期日与复审触发：**到期日 2027-06-30**（与 ADR 存量豁免
同批，见 `docs/guides/software-engineering-process.md` G2 段）。**2026-12-29 复核**：004 的
ZC-017／018／020／021／022／024／025 已按任务验收形态取证收口转 `exercised`，
001 的 Check 529 已按工具链 Python 禁令收口转 `exercised`（见 §3），004 ZC-019（I 域 MCP）已按
验收形态取证转 `exercised`（并行握手有界＋OAuth 授权码与机器凭据完整流程＋缓存跨轮共享＋四版本
矩阵，见 §3），当前剩余 4 条（001 三条：517／518／555＋004 一条：ZC-023）。**2026-12-31 复核**：Check 555 的参照工装已落地为 `whcode-xtask reference-baseline`（ADR-131 §2.6；采集元数据含浏览器／视口／字体／语言／主题／时间／种子、七组表面登记为 `unobserved`、上游 commit `82a618d4` 绑定与重采判定；原始抓取仅落 `local/zcode4-comparison/`，单测 4 项）。但七组表面证据仍须真浏览器采集，故 Check 555 保持 `missing`，不伪造勾选；517／518／ZC-023 未变。

**规则**：

1. 到期日前完成对应实现并取得可复现证据，按原账本证据态规则转 `exercised` 或更高；
2. 到期日未完成者，在 2027-06-30 前逐条重新裁决：缩小判据、转为登记的“有意差异”（须用户批准
   与 ADR）或明确延期并记录理由；不得静默保持 missing；
3. 本表只是缺口登记，不替代各账本自身的门禁；收口以各账本证据态变更为准（见 §3）。

## 1. 001 账本（`specs/001-whcode-harness/checklist.md`）

| Check | 任务／FR | 当前未取得 | 责任域 | 到期日 | 复审触发／退出条件 |
|---|---|---|---|---|---|
| Check 517 | T445／FR-816／ADR-105 | 全局字号渲染缩放、插件市场面、供应商能力徽标、配额面板（无配额数据源，登记缺口）、双端设置同语义（矩阵“有意差异”登记） | GUI／Web 设置 | 2027-06-30 | 设置面补齐或差异获 ADR 批准；`docs/matrices/zcode4-ui-parity.md` 设置相关行转终态 |
| Check 518 | T446／FR-817／ADR-105／ADR-026 | markdown／mermaid 渲染、应用内图片渲染、工具卡内联 diff（GUI 原生预览／白名单／越界拒绝／diff 折叠脱敏已取得） | GUI／Web 预览 | 2027-06-30 | 三类渲染能力补齐或登记为有意差异；`docs/ui/file-display.md`、`diff-viewer.md`、`office-file-preview.md` 对账 |
| Check 555 | T483／FR-852／ADR-131 | ZCode 参照工装未实现（`whcode-dev` 研究子命令）；采集元数据（浏览器、视口、字体、语言、主题、时间、种子）与七组表面证据未取得；上游 commit 重采能力未取得 | 研究工装 | 2027-06-30 | T483 落地并产出采集元数据；`research/zcode4-comparison/` 原始抓取不入库、上游资产不入 `crates/` |

## 2. 004 独立账本（`specs/004-zcode420-full-alignment/checklist.md`）

以下一条对应 P2 域级任务 ZA-023（`specs/004-zcode420-full-alignment/tasks.md`），
各域部分面仍为“部分／缺”并已在矩阵登记目标 FR；逐条补齐前不勾选。ZC-017／018／020／021／022／024／025 已于
2026-12-28、ZC-019 已于 2026-12-29 复核收口转 `exercised`（见 §3）。

| Check | 域与任务 | 当前未取得 | 责任域 | 到期日 | 复审触发／退出条件 |
|---|---|---|---|---|---|
| ZC-023 | M 域前端（ZA-023，FR-811—817 等） | z.M.131／z.M.132 不排期（LIC-022／023）；z.O.124 远程目录浏览未做；其余 M 域面持续收口：z.M.087（markdown 扩展块＋Web 行内图片与画廊）、z.M.088（Web 设置页二级导航与搜索）、z.M.130（Web 外观偏好与 GUI 全局字号缩放）、z.M.075（Web 回到底部按钮）、z.M.076（Web 消息重试）已于 2026-12-31 推进；CI run 与证据见本批提交 | 四端前端 | 2027-06-30 | M 域 59 面按锚点正反用例通过、`frontend-budget` 通过、桌面无 HTML／WebView；四端状态更新 |

## 3. 已收口记录（同日）

- 001 的 12 条迁移占位（533／534／538—543／545／548／549／551）已转 `not-applicable`；
- Check 553／554 已用 CI run `52176340085`（commit `f031ba6d`）转 `exercised`；
- 005 账本 missing 已清零（Check 550—556 范围由 005 自身账本收口，见 `specs/005-*`）。
- **004 复核收口（2026-12-28）**：ZC-017／018／020／022 按任务验收形态复核——判据所列的
  入队保序、空命令、迭代上限、TUI 命令面；扫描分级、去重保序 ≤32、供应链风险登记、无运行期加载；
  未信任不执行、指纹绑定、失败隔离、运行期加载差异；迁移前备份、幂等键、投影 epoch／seq、组织态审计与
  撤销——均已由现有测试取证并满足，改转 `exercised`（004 checklist／tasks 同步）；残余部分面
  按目标 FR 在矩阵登记，本批未改任何矩阵行。证据：CI run `52227987706`（commit `598c8a02`）success。
- **004 复核收口补（2026-12-28）**：ZC-024（N 域安全）复核——威胁模型（`SECURITY.md` 安全不变量、
  `docs/guides/web-deployment-security.md` §2.1、ADR-070、ADR-124）、脱敏断言（`feedback`／`trace`／
  `logging` 测试）、路径边界（`paths::is_within` 与 `ensure_within_workspace` 测试）、反馈包无凭据
  （`bundle_is_redacted_bounded_and_previewable`）齐全，转 `exercised` 并勾选 ZA-024；004 missing 5→4。
- **Check 529 收口（2026-12-28）**：DuckDB 2.0.1 的 CMake 把 Python3 当作可选依赖
  （`find_package(Python3)` 非 REQUIRED，缺 Python 时跳过扩展仓库步骤；上游 PR #11713），
  BSD 证据通道四个工作流移除 `python3` 安装，`bsd-duckdb.sh` 与 `package-freebsd.sh` 的版本记录
  改“不适用”且不再探测；`toolchain-no-python` 新增安装禁令检测（`installs_python`／
  `scan_installs`）与植入样本测试，工作流安装 Python 即失败。CI run `52267554999`（commit
  `5a0b9291`，含 `9b0fa883`）success（五平台 lane／`contract-tests`／`measurements`／
  `supply-chain` 全绿），NetBSD 专项 run `52259954447`（commit `62de1990`）success；001 missing
  4→3，SA-013 剩余 7 条（001 三条＋004 四条）。
- **004 复核收口续（2026-12-28）**：ZC-021（K 域供应商）按验收形态复核——目录声明驱动
  （`model_catalogue_lists_declared_options_with_badges`／
  `model_resolution_requires_catalogue_membership_when_declared`／`registry_parses_bare_array_and_wrapper`）、失效档位留空
  （`resolve_thought_level_leaves_invalid_selection_empty`／
  `explicit_thinking_level_is_validated_against_declaration`／`thought_levels_are_declared_per_model_and_validated`）、API Key 遮蔽
  （新增 `model_catalogue_never_exposes_credentials_or_endpoints`＋
  `credential_value_never_appears_in_results_or_debug`）、无凭据泄漏（`auth_injection_consumes_every_scheme_and_redacts_debug` 等）、
  配额缺数据显式（`local_usage_snapshot_without_anchor_is_empty_and_quota_is_explicitly_absent`）
  均已由测试取证并满足，转 `exercised` 并勾选 ZA-021；残余部分面 z.K.048／051／114／123／124 在矩阵
  登记目标 FR；004 missing 4→3，SA-013 剩余 6 条（001 三条＋004 三条）。
- **004 复核收口续（2026-12-28）**：ZC-025（O 域远程协作）按验收形态复核——分享脱敏自校验
  （`share_bundle_redacts_secrets_and_self_verifies` 的 sha256 覆盖与凭据／令牌不入包）、五态恢复
  （`state_codes_are_stable_and_only_connected_is_online`／
  `automatic_recovery_exhausts_with_real_attempt_count`／`success_resets_and_manual_retry_restarts_from_zero`）、
  自动化幂等审计（`tick_is_idempotent_per_slot_and_key_is_stable`／
  `run_due_executes_once_per_slot_across_reloads`／
  `claim_due_consumes_slot_without_advancing_attempts_and_returns_spec`／
  `complete_due_records_outcome_persists_failure_disable`）、远控差异或批准记录（z.O.098／100／119，
  LIC-005／010／011）均已由测试取证并满足，转 `exercised` 并勾选 ZA-025；残余部分面
  z.O.097／101／112／123／124 在矩阵登记目标 FR；`ui-matrix check` 与 `whcode4_parity` 通过；CI run
  `52296262941`（commit `29ee6aec`，分支 dispatch）success；004 missing 3→2，SA-013 剩 5 条
  （001 三条＋004 两条：ZC-019／023）。
- **004 复核收口续（2026-12-29）**：ZC-019（I 域 MCP）按验收形态取证——并行握手
  `run_bounded(servers, io_gate())` 有界并行＋排序＋失败逐条记录
  （`parallel_handshake_is_bounded_and_sorted`（4 个 1000 ms 慢服 < 3.5 s）、
  `parallel_handshake_records_every_failure`，上游 `connectConfiguredServers` 以 `Promise.all`
  并建连已在 `local/zcode-src/apps/zcode-cli/packages/adapters/src/mcp/index.ts` 核验）；OAuth
  授权码与机器凭据完整流程（`whcode-mcp::oauth_flow`：PRM RFC 9728→AS RFC 8414→DCR RFC 7591／
  固定 client→PKCE S256→本机回环→令牌交换、`ensure_valid_token`、`force_refresh_token` 401 重试
  一次）＋令牌存储 OS 凭据库为主私有文件回退（`whcode-platform::credentials`、ADR-145）＋
  `whcode mcp auth login／status／clear`（测试 `authorization_code_flow_stores_token_and_manager_connects`／
  `client_credentials_token_is_fetched_and_stored`）；缓存装配根跨轮共享（`LlmContext.mcp_cache`，
  `manager_uses_shared_catalog_cache_and_version_key`）；协议版本矩阵四版本（2024-11-05／2025-03-26／
  2025-06-18／2025-11-25）协商通过。转 `exercised` 并勾选 ZA-019；残余部分面 z.I.039
  （TUI／GUI／Web 交互授权入口未接）在矩阵登记目标 FR；矩阵 I 域行已更新（z.I.037／041 四端
  已对齐、z.I.039 CUI 已对齐／其余部分），`ui-matrix check`（149/89/23）与 `whcode4_parity`（7）
  通过；004 missing 2→1，SA-013 剩 4 条（001 三条＋004 一条：ZC-023）。CI run `52359035963`（commit `1dd6bdbf`，分支 dispatch）success。
- **z.M.108 收口（2026-12-29）**：Web 已发送行附件预览落点——`TurnStarted.attachment_items`（名称＋类型元数据，不含字节，ADR-128 §2.4）经投影挂到该 turn 第一条用户输入行（`ProjectionRow::UserInput.attachments`，0 信任校验＋有界），`chat.js` 渲染只读 `proj-attachments` chips（名称＋类型着色，无附件不渲染）；测试 `user_row_carries_attachment_items_only_from_started_payload`；z.M.108 四端已对齐（z.M.064 并行索引已由并行会话收口）。另修复并行提交 `6a9fa541` 引入的 rustdoc 断链（`skills.rs` 文档注释链接私有 `SKILL_ROOTS`）使 supply-chain 通过；CI run `52396959965`（commit `36c4a960`，分支 `ci/zm108-fix` dispatch）success。ZC-023 仍 missing，剩余 z.M.135／z.M.074／z.M.131-132（不排期）／z.O.124。
- **z.M.074 收口（2026-12-29）**：GUI 无边框自绘标题栏与窗控（ADR-146 D1—D6）——平台层
  `window_platform_specific()`（Windows 下 `undecorated_shadow: true`、`corner_preference: Round`，
  其余平台默认；`iced_core` 可选依赖经 Cargo feature `iced` 隔离，经用户批准）、`window_controls_style()`／
  `desktop_corner_profile()`；GUI `window::Settings { decorations: false, platform_specific }`、
  `Chrome::desktop_for_platform()`、`content_corner_radius`（Windows 11 最大化转直角，其余既有外圆角）、
  `main_view_header` 主菜单按钮位于自绘窗控左侧、`draft_drag_bar`（草稿态 48px 轻量拖拽顶栏）、
  `resize_bands`（八向缩放带，边缘 6px）、标题栏右键系统菜单（`Message::WindowSystemMenu` →
  `show_system_menu`）、`Resized` 回写 `is_maximized`；测试
  `content_corner_radius_follows_windows_version_and_maximized`／`window_maximized_updates_chrome_and_content_corner_radius`／
  `undecorated_window_renders_resize_bands_and_draft_bar`／`draft_state_uses_lightweight_top_bar`
  （`tests/titlebar.rs`）；矩阵 z.M.074 转已对齐（`ui-matrix check` 149/90/23）；提交 `5a72b248`（平台基础）、
  `664b6cde`（GUI）；真机 Windows 10／11 × 普通／最大化四组合未取得，登记
  `artifacts/gui-titlebar-evidence-2026-12-29.md`。并行会话同批收口 z.M.135（`56ce336f`）与 z.M.089（`2a9ee728`）。
  ZC-023 仍 missing，剩余 z.M.131-132（不排期）／z.O.124。
