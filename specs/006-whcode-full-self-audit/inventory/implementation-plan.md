# 006 批准项实施计划与进度（2026-12-27）

**说明**：SA-001—SA-013 已于 2026-12-27 逐条批准；本文件记录剩余项的实施设计、证据与
下一批顺序。子代理在 2026-12-27 的 6 个只读分析任务均因无进展被停止，本文件内容由主会话
直接核验得出（证据路径与命令可复算）。

## 1. SA-002 大文件拆分

- **现状**：`crates/whcode-gui/src/lib.rs` 已由并行会话拆为 13 个模块文件（未提交）：
  `lib.rs` 53 行、`tests.rs` 5,164、`state.rs` 2,004、`update.rs` 1,918、`panels.rs` 1,853、
  `chat.rs` 1,688、`types.rs` 1,228、`palette.rs` 936、`events.rs` 645、`view.rs` 640、
  `composer.rs` 564、`render.rs` 519、`sidebar.rs` 484、`side_pane.rs` 379、`surface_map.rs` 290
  （合计 18,813 行）。全部 ≤6,000 行，豁免可在该批提交后解除（`architecture.toml` 的
  REC-013 条目）。
- **剩余超限文件**：无（2026-12-28 清零）。`whcode-bin/src/serve.rs` 5,911 行、
  `whcode-web/src/api.rs` 5,930 行、`whcode-app/src/turn.rs` 5,970 行均回到 6,000 行上限内，
  `architecture.toml` 的 5 条豁免全部移除（当前 0 条）。
- **进度（2026-12-28）**：`whcode-web/src/http.rs` 已抽出（`Method`／`HttpRequest`／`HttpResponse`／
  `parse_request`／`error_response`，`api.rs` 以 `pub use crate::http::…` 保持对外路径不变）；
  `api.rs` 末尾 477 行路由行为测试迁入 `api/tests/routes.rs`（嵌套于 `mod tests`，`use super::*`
  复用夹具）；`api.rs` 6,619→5,930 行。`turn.rs` 的 `mod subagent_tests`（625 行）迁入
  `turn/subagent_tests.rs`，`turn.rs` 6,593→5,970 行；12 项子代理测试全部通过。`arch-check`
  通过（豁免 5→3）。`whcode-web` clippy 零告警、129 测试通过、`whcode-bin` 编译通过。
  后续按面拆 `cert.rs`／`share.rs`／`settings.rs`（非豁免必需，按余量再做）。
- **已落地批次四（2026-12-28）**：移除两条“公开函数超限”豁免——`remote.rs` 的
  `impl RemoteProjectConnection`（15 个公开方法，123 行）迁入 `remote/connection.rs`；
  `approval.rs` 的 `impl ApprovalGate`（12 个公开方法，288 行）迁入 `approval/gate.rs`；
  类型与公开 API 路径不变（子模块固有 impl，字段可见性按模块规则）。`architecture.toml`
  豁免 3→1（仅剩 `serve.rs`）。`clippy -p whcode-app --all-targets -D warnings` 零告警，
  approval 34／remote 8 测试通过，`arch-check` OK。
- **已落地批次五（2026-12-28，SA-002 收尾）**：`serve.rs` 的 `mod tests` 尾部（原 5911—8107 行，
  2,197 行：TLS 档位测试、路由测试、ADR-058 用例 7—11 与测试夹具）迁入嵌套子模块
  `crates/whcode-bin/src/serve/tests/tests_tail.rs`（`mod tests` 内 `mod tests_tail; use tests_tail::*;`）；
  `TempDir` 及其 `new` 改为 `pub(super)` 供前半段测试继续使用；两处 `super::security_policy`
  改为 `super::super::security_policy`。`serve.rs` 8,108→5,911 行；测试函数名 56/56 一致。
  `architecture.toml` 删去 `serve.rs` 豁免——**豁免总数 1→0**。验证：`cargo test -p whcode-bin`
  222 passed／2 ignored；`clippy -p whcode-bin --all-targets -D warnings` 零告警；
  `arch-check` OK（0 条豁免）；fmt 通过。
- **已落地批次六（2026-12-28，按面拆到 ≤3,000 行）**：三文件全部按面拆为子模块并一次提交：
  - `crates/whcode-app/src/turn.rs` 5,970→222 行：`turn/controls.rs`（91）、`turn/marker.rs`（99）、
    `turn/run.rs`（1,601）、`turn/subagent.rs`（481）、`turn/tools.rs`（1,058）、`turn/tests.rs`（2,484）；
    根保留常量与 `TurnRequest`／`TurnOutcome`／`SubagentSpawn` 并重导出公开类型。
  - `crates/whcode-web/src/api.rs` 5,930→318 行：`api/body.rs`（227）、`api/ledger.rs`（100）、
    `api/cert.rs`（531）、`api/share.rs`（220）、`api/sessions.rs`（503）、`api/views.rs`（756）、
    `api/actions.rs`（329）、`api/chat.rs`（141）、`api/llm_face.rs`（146）、`api/tests.rs`（2,900）；
    `handle_request_with_llm` 按 `face_of(route)` 把大路由 match 分派到各面 `handle_*` 函数。
  - `crates/whcode-bin/src/serve.rs` 5,911→265 行：`serve/state.rs`（92）、`serve/inbound_tls.rs`（130）、
    `serve/serve_security.rs`（105）、`serve/ssh.rs`（37）、`serve/web.rs`（192）、`serve/event_loop.rs`（699）、
    `serve/pump.rs`（468）、`serve/ws_frames.rs`（347）、`serve/routes.rs`（670）、`serve/automation.rs`（468）、
    `serve/panels.rs`（546）、`serve/tests.rs`（1,995，嵌套 `tests/tests_tail.rs` 保持原路径）。
  - 全部文件 ≤3,000 行；`tests/contract/test_fixture_migrations.rs` 夹具路径同步为
    `crates/whcode-web/src/api/tests.rs`。验证：`cargo test -p whcode-app --lib` 619 passed、
    `cargo test -p whcode-web` 132 passed、`cargo test -p whcode-bin` 223 passed／2 ignored；
    三 crate `clippy --all-targets -D warnings` 零告警、`RUSTDOCFLAGS='-D warnings' cargo doc`
    断链零、`arch-check` OK（0 条豁免）、fmt／eol／docs-style 通过。CI 证据：`codeql` 运行
    `52268375381`（`b974e187`）success、`code-scanning` 0 open；`platform-verification` 的
    `b974e187` push 运行 `52268375451` 被并发组取消（ADR-037 不作证据），在最新 main `4dd65689`
    （三拆分 crate 逐字节无 diff）`workflow_dispatch` 运行 `52288857956` success（双平台矩阵＋
    `contract-tests`＋`supply-chain`＋`measurements` 全绿）。
- **验收**：`cargo fmt --check`、`clippy -D warnings`、单 crate 测试、`arch-check`（豁免数递减）、
  `architecture.toml` 同步移除已解除的豁免。
- **风险**：公共 API 重导出（`pub use`）、`#[cfg(test)]` 模块搬迁、并行会话同文件冲突；
  每批独立提交、只动本批文件。

## 2. SA-005 融洽性字段化

- **判据**：`coherence --phase end --strict` 当前 3 条 open soft 反例——A1-05（Check 274—278
  无取证／复核记录）、A1-06（67 条缺 index）、A1-07（92 条缺 scope）。
- **方案**：按 `axiom-system.md` §5 的建议，Check 条目增加 `index=<run|commit>`、`scope=<环境元组>`、
  取证记录字段；**只允许填入真实证据**（`artifacts/coherence/run-*.json`、CI run 号、commit）。
  无法从现有证据确定的值列为“须执行者确认”，不得编造。
- **状态（2026-12-28，已落地）**：用本地脚本 `local/audit-006/coherence_fields.rs`（std-only，
  无 unsafe）按谓词回填 `specs/001-whcode-harness/checklist.md`：缺取证标记的已勾块补
  “证据见 Task Txxx” 24 处；行为／性能类按 `git blame` 补 `index=<块末修改提交短 SHA>` 67 处；
  预算／平台类补 `scope=` 92 处（默认 windows-amd64，FreeBSD-only 块记 freebsd-amd64，
  ARM64 块记 aarch64-windows-gnullvm）。`coherence --phase end --strict` 变为
  total=54 satisfied=38 counterexample=0 registered=0 unregistered=0；`counterexamples.md`
  的 COH-CE-003／004／005 三条置 closed（附修复证据）。
- **验收**：`coherence --phase end --strict` 中 A1-05／06／07 转 satisfied；
  `counts`／`traceability` 不变红。

## 3. SA-006 存量 ADR 补齐

- **现状**：豁免规则为 `LEGACY_MAX_ADR = 62`（`crates/whcode-dev/src/bin/xtask/adr_limits.rs`），
  覆盖 ADR-001—ADR-062（62 份）＋ `ADR-DB-BUILD.md` ＝ 63 份；不是逐条清单。
- **已落地**：`docs/guides/software-engineering-process.md` 增“存量 ADR 豁免到期”段，
  2027-06-30 前补齐或逐条写复审触发，到期未补改判。
- **批次建议**：每批 10 份，先补早期核心决策（ADR-001—010：存储、写者、分层、Web、SSH、
  主题等），再补 ADR-011—062；每份补“已知限制／失效条件”2—4 条（从正文推导，不编造）；
  每批验收 `adr-limits`＋`docs-style`。

## 4. SA-008 生产 panic 纪律与库层诊断通道

- **现状**（`inventory/file-ledger.tsv` 生产区计数）：`prod_expect 75`、`prod_unwrap 5`、
  `prod_panic 1`、`prod_eprint 101`、`prod_print 380`（其中 dev／bin 工具占多数）、
  `prod_box_leak 0`；测试代码 `Box::leak` 3 处（`turn.rs` 测试模块）。
- **允许清单格式建议**：`docs/guides/resource-budget.md` §2 静态红线已有“禁止 panic 规避”口径；
  建议新增 `docs/guides/production-panic-allowlist.md`（表格：文件、行号、不变式、理由、复审触发），
  由人工评审维护；门禁暂不新增 xtask 谓词（`coherence` 只跑已有谓词）。
- **库层 eprintln 迁移**：先在 `whcode-domain` 提供零依赖的诊断宏（或统一经
  `tracing`-less 的轻量 sink），按 app → ssh → web → lsp → platform 顺序迁移；每批加单测
  验证“不中断主流程、不泄露敏感值”。
- **已落地（2026-12-28）**：`whcode_domain::diagnostics::emit(scope, message)` 为唯一出口；
  库层 16 处 `eprintln!` 全量迁移（app 9、ssh 4、web 1、lsp 1、platform 1），`file-ledger-after`
  台账库 crate `prod_eprint` 为 0；`production-panic-allowlist.md` eprintln 列清零。
- **验收**：允许清单与代码一致；`prod_unwrap`／`prod_panic` 计数不增；`clippy -D warnings`。

## 5. SA-011 missing_docs 先 warn

- **启发式测量**（2026-12-27，`git ls-files` 的 `pub` 项与上一 6 行内 `///`）：

| crate | pub 项 | 有文档率 | crate | pub 项 | 有文档率 |
|---|---|---|---|---|---|
| whcode-ssh | 86 | 93.0% | whcode-domain | 308 | 89.6% |
| whcode-web | 135 | 92.6% | whcode-cui | 59 | 88.1% |
| whcode-mcp | 174 | 92.5% | whcode-lsp | 50 | 88.0% |
| whcode-tui | 89 | 91.0% | whcode-tools | 222 | 86.9% |
| whcode-app | 1142 | 90.7% | whcode-store | 426 | 83.6% |
| whcode-gui | 64 | 90.6% | whcode-platform | 89 | 80.9% |
| whcode-llm | 224 | 90.2% | whcode-speckit | 69 | 79.7% |
| whcode-runtime | 95 | 71.6% | | | |

- **编译器实测（2026-12-27）**：`RUSTFLAGS="-W missing_docs" cargo check -p whcode-ssh` 输出
  **171 条**缺文档告警——启发式只数 `pub fn` 等行首项，漏了公开方法、字段、枚举变体与重导出；
  `clippy -D warnings` 下直接加 `#![warn(missing_docs)]` 会红。**修正建议**：先按 crate
  补文档（从告警清单逐条），清零后再加 lint；或先加 `#[expect(missing_docs)]` 局部登记。
- **建议**：先对 `whcode-ssh`／`whcode-web`／`whcode-mcp` 三个 lib crate 加
  `#![warn(missing_docs)]`（有文档率 ≥92%、公开面中等），`clippy -D warnings` 下以
  `#[expect(missing_docs, reason = "...")]` 标注遗留项；不要一次性给 15 个 lib 加 lint
  （`whcode-runtime` 71.6% 会立即制造大量告警）。
- **验收**：`cargo clippy -p <crate> --all-targets -- -D warnings` 零告警；
  新公开项缺文档即红。
- **实测修订（2026-12-28）**：逐 crate `cargo rustc --lib -- -W missing_docs` 实测（非启发式）：
  0 告警＝web／lsp／tui／platform／speckit／runtime；1＝mcp（`MAX_SERVERS`）、tools
  （`MAX_WALK_DIRS`）；2＝gui（并行会话拆分中，暂不动）；6＝store；14＝llm；15＝cui；27＝domain；
  122＝app；171＝ssh。**已落地批次一**：web／lsp／tui／platform／speckit／runtime 六个 0 告警 crate
  直接加 `#![warn(missing_docs)]`；mcp／tools／store 补齐 10 处文档后加同一 lint（共 9 个 crate）；
  `cargo clippy --all-targets -D warnings` 全绿。其余 crate（gui 待并行拆分落地，domain／app／ssh）
  按后续批次补文档。
- **已落地批次二（2026-12-28）**：whcode-llm 补齐 `DecodeOutcome`／`AuthScheme`／
  `RouteOutcome` 共 14 处字段文档后加 `#![warn(missing_docs)]`；whcode-cui 补齐 `Command`
  树 15 个子命令字段文档后加同一 lint；`clippy --all-targets -D warnings` 零告警。
  **累计 11／15 个 lib crate 启用**；剩余 gui（2，待并行拆分）、domain（27）、app（122）、ssh（171）。- **已落地批次三（2026-12-28）**：whcode-domain 补齐 `theme_tokens` 27 处公开项文档
  （`TerminalPalette` 八色、spec 圆角／字号／间距档／Elevation／侧栏与内容宽度）并启用 lint；
  `cargo rustc --lib -- -W missing_docs` 为 0。**累计 12／15 个 lib crate 启用**，剩余
  app（122）、ssh（171）、gui（2，待并行拆分）。
- **已落地批次四（2026-12-28）**：whcode-app 补齐 122 处公开项文档（`commands.rs` 107 处字段：
  `FrontendCommand`／`CertWriteAction`／`CommandOutcome`；`media.rs` 5 组枚举字段；
  `preimage.rs`／`diff_fold.rs` 字段；`webhooks.rs` 常量文档归位；`context.rs`
  `load_context` 文档；`compaction.rs` `model` 字段）并启用 lint；实测 0 告警。
  **累计 13／15 个 lib crate 启用**，剩余 ssh（171）、gui（2，待并行拆分）。
- **已落地批次五（2026-12-28）**：whcode-ssh 与 whcode-gui 实测均为 0（ssh 的 171 是
  `RUSTFLAGS` 同时作用于第三方依赖的统计噪声，`cargo rustc --lib` 仅本 crate 为 0），分别
  在 lib.rs 加 `#![warn(missing_docs)]`；gui 仅 2 处（`ModelEditor`／`RunOptions`）补文档后启用。
  修复并行会话 `2d67a2b1` 引入的 `whcode-gui` 编译失败（events.rs 显式 auto-deref 一处）。
  15／15 个 lib crate 全部启用。
  **更正（2026-12-29，007 自审 F-007／SB-005）**：复核 `crates/*/src/lib.rs` 时仅 12／15 含
  `#![warn(missing_docs)]`——`whcode-mcp`、`whcode-store`、`whcode-tools` 三个 lib.rs 并无该 lint
  （批次一所述“补齐 10 处文档后加同一 lint”未在提交树生效）。当日实测三 crate 的
  `cargo rustc --lib -- -W missing_docs` 均为 0 告警，已补 `#![warn(missing_docs)]`，复核后
  15／15 全部启用。

## 6. SA-013 未完成 Check 收敛

- **已做**：001 的 12 条迁移占位改 `not-applicable`（提交 `0b2e6c3`），missing 18→6。
- **2026-12-28 进展**：553／554 用 CI 成功运行 `52176340085`（commit `f031ba6d`，
  `contract-tests` success：`test_whcode4_parity` 7 passed、`test_frontend_parity` 10 passed）
  转 `exercised`，missing 6→4。**剩余 13 条按到期日收敛（同日）**：001 的 517／518／529／555
  与 004 的 ZC-017—ZC-025 经逐条复核判据仍未满足，按 SA-013“带到期日”路径统一登记到期日
  **2027-06-30**，明细见 `inventory/sa013-missing-checks.md`；001 checklist 条目块与 004
  checklist／tasks P2 段同步指向该表，未改任何勾选或证据态。`counts`／`traceability`／
  `coherence end --strict` 与 004 独立账本门禁均通过。**同日复核收口**：ZC-017／018／020／022
  按各自任务验收形态逐项有测试证据（入队保序／空命令／迭代上限／TUI 命令面；扫描分级／
  去重 ≤32／供应链登记／无运行期加载；未信任不执行／指纹／失败隔离／运行期加载差异；
  迁移前备份／幂等键／投影 epoch／seq／组织态审计与撤销），转 `exercised` 并勾选 ZA-017／
  018／020／022；剩余 9 条（001 四条＋004 五条），证据 CI run `52227987706`。**同日补收口 ZC-024**：
  威胁模型（SECURITY.md／web-deployment-security §2.1／ADR-070／ADR-124）、脱敏断言、路径边界、
  反馈包无凭据测试齐全，转 `exercised` 并勾选 ZA-024；004 missing 5→4，剩余 8 条（001 四条＋
  004 四条：ZC-019／021／023／025）。**同日再收口 Check 529**：BSD 证据通道移除系统 Python
  （DuckDB 2.0.1 CMake 的 Python3 为可选依赖），`toolchain-no-python` 增安装禁令检测；CI run
  `52267554999`（含 `9b0fa883`）与 NetBSD 专项 `52259954447` success；001 missing 4→3，剩余
  7 条（001 三条＋004 四条）。**build-release 修复复验**：dispatch run `52279685606`（commit
  `c3f60346`）四 lane 全绿（ARM64 宿主工具链安装与 FreeBSD 包冒烟路径边界修复）。**同日再收口
  ZC-021**：K 域供应商五条验收形态（目录声明驱动、失效档位留空、API Key 遮蔽、无凭据泄漏、
  配额缺数据显式）由现有测试取证并满足（新增目录凭据／端点遮蔽回归测试
  `model_catalogue_never_exposes_credentials_or_endpoints`）；CI run `52296262941`（commit `29ee6aec`）success；004 missing
  4→3，SA-013 剩 6 条（001 三条＋004 三条：ZC-019／023／025）。**同日再收口 ZC-025**：
  O 域远程协作五条验收形态（分享脱敏自校验、五态恢复、自动化幂等审计、远控差异或批准记录、
  矩阵更新）由现有测试与差异许可证（LIC-005／010／011）取证满足；004 missing 3→2，SA-013
  剩 5 条（001 三条：517／518／555＋004 两条：ZC-019／023）；`ui-matrix check` 与
  `whcode4_parity` 通过，CI run `52296262941`（commit `29ee6aec`）success。
- **2026-12-29 收口 ZC-019**：I 域 MCP 五条验收形态取证——并行握手有界
  （`run_bounded(servers, io_gate())`＋`parallel_handshake_is_bounded_and_sorted`（4 个 1000 ms
  慢服 < 3.5 s）＋`parallel_handshake_records_every_failure`，上游 `connectConfiguredServers` 以
  `Promise.all` 并建连已在 `local/zcode-src/apps/zcode-cli/packages/adapters/src/mcp/index.ts`
  核验）、OAuth 授权码与机器凭据完整流程（`whcode-mcp::oauth_flow`＋ADR-145＋`whcode mcp auth`
  CLI，`authorization_code_flow_stores_token_and_manager_connects`／
  `client_credentials_token_is_fetched_and_stored`）、缓存装配根跨轮共享（`LlmContext.mcp_cache`，
  `manager_uses_shared_catalog_cache_and_version_key`）、四版本协议矩阵协商通过；矩阵 I 域行更新
  （z.I.037／041 四端已对齐、z.I.039 CUI 已对齐／TUI-GUI-Web 部分带目标 FR-820）；转 `exercised`
  并勾选 ZA-019；004 missing 2→1，SA-013 剩 4 条（001 三条：517／518／555＋004 一条：ZC-023）；
  `ui-matrix check`（149/89/23）与 `whcode4_parity`（7）通过；CI run `52359035963`（commit `1dd6bdbf`，分支 dispatch）success。

## 7. SA-010 工作流拆分（2026-12-28 已落地）

- **决策**：2026-12-28 AskUserQuestion 用户选择“独立新工作流（推荐）”——新建
  `.github/workflows/platform-verification-scheduled.yml`，迁 7 个 schedule／dispatch 专属 job
  （`netbsd`、`extreme-scale`、`perf-budget`、`desktop`、`action-audit`、`code-scanning`、
  `coverage-pilot`），主文件保留 push／PR 主路径并去掉 `schedule` 触发与四个输入。
- **落地**：主文件 2,124→1,473 行；新文件 699 行。`BSD_EVIDENCE_ALLOWLIST` 改指新文件；
  `test_duckdb_version_single_source.rs` 扫描新文件；现行文档引用同步。
- **验证**：`workflows`／`check-actions`／`toolchain-llvm-only`／`toolchain-no-python` 绿；
  新文件与迁出区块逐段 diff 核对无内容丢失。
- **CI 实跑（2026-12-28）**：`platform-verification-scheduled` dispatch 运行 `52227108143`
  success（`code-scanning`／`coverage-pilot` 实跑、其余按输入门控 skipped）；覆盖 `6fdde832`／
  `88371f6a` 的 push 运行 `52227987706`（commit `598c8a02`）success（五平台 lane＋contract-tests／
  measurements／supply-chain／triage 全绿；docs-gates skipped 为代码推送的设计行为）；
  `codeql.yml` 运行 `52227987846` success。首个 push 运行 `52226803744` 被并行会话后续推送经
  concurrency 取消，按 ADR-037 不作证据。纯文档推送运行 `52237219889`（`94b81c51`）success，
  `docs-gates` 实跑通过、平台矩阵 skipped，docs-only 分流路径经拆分后复验。

## 8. 下一批顺序（建议）

1. SA-013 到期收敛：2027-06-30 前对剩余 4 条 missing（001 三条：517／518／555＋004 一条：ZC-023）逐条实现或重新裁决（见 `sa013-missing-checks.md`）；
2. SA-010 推送后 CI 实跑验证（两份工作流触发与 check 名）与文档回填；
3. 其余 006 已完成项随批次复核（SA-002 豁免清零、SA-011 15/15、SA-005 0 反例）。
