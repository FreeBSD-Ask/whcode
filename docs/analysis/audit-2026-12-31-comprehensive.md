# 2026-12-31 全仓深度审计报告：逐模块逐文件核查、CI 修复与缓存／构建／清理治理

- **审计日期**：2026-12-31
- **基线提交**：`059643af`（`main`，`origin/main` 同步）；工具链 `rustc 1.101.0 (4fe83d837 2026-12-22)`，宿主 `x86_64-pc-windows-gnullvm`，llvm-mingw `20261215`
- **范围**：17 个成员 crate（416 个 `.rs`、约 283,000 行）、`tests/`（44 个 `.rs`）、`docs/`（252 个 `.md`）、`specs/`（221 个文件）、`.github/`（6 个工作流＋7 个脚本）、根目录治理文件、本机 `target/`／`local/`／系统 TEMP 实况，以及 2026-12-30 两份审计报告与 006／007 自审台账
- **方法**：证据层级遵循 `AGENTS.md` §4.2（代码／命令实测 ＞ 文档）；逐文件自动化核查（编译、clippy、fmt、分层、布局、架构、EOL、文风、Python 禁令、LLVM 铁律、供应链、语义门禁）＋高风险模块逐行审读＋对既往审计结论逐条对账磁盘事实。全文不使用“批准即通过”口径：无法取得证据者明标 `[待验证]`／`missing`
- **关联治理件**：ADR-147、ADR-148、ADR-131 §2.6、FR-852／FR-853／FR-854、SA-013 收敛登记、`docs/analysis/audit-2026-12-30-comprehensive.md`、`artifacts/whcode-deep-audit-2026-12-30.md`

## 1. 结论总览

基线 `main` 存在**两项红灯**：
1. `platform-verification` run `52792423331`（commit `059643af`）的 `coherence --phase pre` 失败，本地复现 `counterexample=2 unregistered=2`：ADR-148 缺“复审触发／失效条件”表述，违反公理 `COH-A8-02` 并连带 `COH-M1-04`；
2. `SonarCloud Code Analysis` 为 failure，12 条存量问题（6 条 `javascript:S930`、2 条 `javascript:S8786`、2 条 Web 无障碍、2 条 `rust:S7493`）。

此外 `check-actions --online` 检出 3 个 VM action 落后于上游最新版本，违反 `AGENTS.md` §5.1 铁律；`setup-windows-llvm --print-env` 在本机 TUNA 镜像下无法安装补丁号命名的 gnullvm 工具链；测试夹具仍存在约 150 处手写 `std::env::temp_dir()`，且 `clean --record` 同秒覆盖证据、递归 `dir_size`、`artifacts/whcode-deep-audit-2026-12-30.md` 尾部误留 `EOF`/`echo` 行、`rust-toolchain.toml` 实测值未回填、`standards-baseline.md` 的 ISO/IEC 25051 版本表述不一致。

| 类别 | 发现数 | 本批已闭环 | 部分推进／如实登记 |
|---|---:|---:|---:|
| CI 红灯与 action 版本铁律 | 3 | 3 | 0 |
| 缓存／构建／垃圾清理工程 | 8 | 8 | 0 |
| 测试资源与结构治理 | 4 | 4 | 0 |
| 供应链与文档事实核查 | 5 | 5 | 0 |
| 既往审计重审与 SA-013 | 5 | 4 | 1（Check 555 工装落地，七组表面证据仍 `unobserved`） |

## 2. 逐模块逐文件自动化核查矩阵

下表按 17 个成员 crate 与 `tests` 包列出逐文件核查范围与门禁结果。全部文件在最终提交上通过 `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all --check`、`cargo test --locked --workspace -- --skip extreme_scale`、`whcode-xtask arch-check`、`eol`、`docs-style`、`toolchain-llvm-only`、`toolchain-no-python`、`python-inventory`；单模块特有发现见 §3。

| 模块 | 文件数／行数 | 依赖边（architecture.toml） | 逐文件核查结果 |
|---|---:|---|---|
| `whcode-domain` | 21 / 6,290 | `[]`（叶子） | 契约 6/6；`i18n.rs` 已有 `TempRoot` 守卫，无需迁移；禁止内部依赖通过 |
| `whcode-platform` | 13 / 4,107 | `whcode-domain` | 唯一允许 `cfg(target_os)`；`testing.rs` 新增线程局部清理簿与作用域守卫 |
| `whcode-store` | 44 / 22,203 | `domain, platform` | 唯一 DuckDB 写者；`test_util.rs` 共享根改常驻 `OnceLock<TempDir>` 防止跨线程误删 |
| `whcode-tools` | 16 / 9,089 | `domain` | 4 处夹具迁移；`paths.rs`／`builtins.rs`／`lsp.rs`／`patch.rs` 已核对 |
| `whcode-llm` | 18 / 12,202 | `domain` | `http/client.rs`、`http/profile.rs` 临时凭据文件改守卫；`t` 无关 |
| `whcode-runtime` | 15 / 4,096 | `domain, platform` | 生产路径 `gitbash.rs`／`python.rs` 私有临时文件保留原实现（经编译实测识别并恢复） |
| `whcode-speckit` | 8 / 1,981 | `domain` | 无手写临时目录，门禁全绿 |
| `whcode-mcp` | 15 / 8,820 | `domain, runtime, platform` | 15 处夹具迁移；`oauth_flow.rs`／`trust.rs`／`manager.rs` 逐项核对 |
| `whcode-lsp` | 4 / 1,889 | `domain, runtime` | 4 处夹具迁移；`client.rs`／`config.rs` 路径游标已核对 |
| `whcode-tui` | 14 / 9,884 | `domain, app, platform` | 无 6500 行覆写，`lib.rs` 3849 行 ≤6000 |
| `whcode-cui` | 8 / 3,033 | `domain, app, platform` | 门禁全绿 |
| `whcode-web` | 23 / 11,993 | `domain, app, platform` | 2 处夹具迁移；前端 `app.js`／`chat.js`／`chat.html` 修复 SonarCloud 6 条问题，预算仍达标 |
| `whcode-ssh` | 7 / 5,993 | `domain, app, platform` | 2 处夹具迁移；密钥／信任文件夹具核对 |
| `whcode-gui` | 27 / 23,476 | `domain, app, platform` | 2 处夹具迁移；原生渲染铁律（无 WebView）门禁通过 |
| `whcode-app` | 84 / 55,387 | `domain, store, platform, …` | 28 处夹具迁移；`share.rs`／`workspace_trust.rs` 文件/目录分类逐项修正 |
| `whcode-bin` | 44 / 28,759 | 装配根 | 19 处夹具迁移；`bench.rs` 生产路径回退保持原守卫 |
| `whcode-dev` | 55 / 30,204 | `[]`（不依赖内部 crate） | 新增 `src/testing.rs` 与 `reference_baseline.rs`；修复 `clean.rs`／`cache.rs`／`setup_windows_llvm.rs`／`web_cdp_common.rs` |
| `tests` | 44 / — | 契约／集成／稳定性／崩溃 | 14 处夹具迁移；`test_util.rs` 共享根目录修复 |

## 3. 逐项问题清单（位置、证据、严重程度、影响、修复建议与状态）

### 3.1 高（High）

| ID | 位置 | 证据 | 严重程度 | 影响范围 | 修复建议与状态 |
|---|---|---|---|---|---|
| A31-01 | `docs/adr/ADR-148-dependency-alternative-evaluation.md` | `coherence --phase pre` 本地与 CI run `52792423331` 均报 `CE COH-A8-02`、`CE COH-M1-04`；ADR-148 原文只有“触发条件”而无“复审／失效条件”措辞 | 高 | `main` CI 红灯，阻断发布 | **已修复**：追加“§5 已知限制与失效条件”，4 条复审触发均绑定命令＋判定规则（ADR-046）；`coherence --phase pre` counterexamples 2→0 |
| A31-02 | `crates/whcode-web/frontend/chat.js:176` 等 6 处 | SonarCloud `javascript:S930`（CRITICAL）6 条；`chat.js` 的 `t` 仅 2 参，却 6 处按 3 参调用传 `{message}`／`{seq}`／`{error}`／`{detail}` | 高 | CI SonarCloud 红灯；且 i18n 占位符实际未被替换（真实功能缺陷） | **已修复**：`t(key, fallback, args = {})` 与 `app.js`／`settings.js` 同口径插值，6 条 CRITICAL 消除 |
| A31-03 | `.github/scripts/action-versions.json`＋4 份工作流 | `whcode-xtask check-actions --online` rc=1：`vmactions/freebsd-vm v1.6.1→v1.6.2`、`netbsd-vm v1.5.3→v1.5.5`、`openbsd-vm v1.4.9→v1.5.0` | 高 | 违反 §5.1 最新版本＋固定 SHA 铁律；每周 `action-audit` 必红 | **已修复**：`check-actions --update` 刷新清单并同步 5 处 `uses:` SHA 与版本注释；离线／在线门禁均 rc=0 |
| A31-04 | `crates/whcode-platform/src/testing.rs`、`crates/whcode-dev/src/testing.rs` | 首版进程级 `LazyLock` 登记簿在 Rust 中不会于进程退出析构，实测 TEMP 残留增长；`whcode-store/src/test_util.rs` 共享根被首个测试线程退出时删除，致 5 条 store 测试失败 | 高 | 测试夹具回收失效或跨线程误删共享根 | **已修复**：改线程局部 `RefCell<ThreadCleanup>`（每条测试线程退出时析构）＋作用域 `TempDir`；共享根 `test_util.rs` 改常驻 `OnceLock<TempDir>`；`whcode-store` 252/252 通过 |

### 3.2 中（Medium）

| ID | 位置 | 证据 | 严重程度 | 影响范围 | 修复建议与状态 |
|---|---|---|---|---|---|
| A31-05 | `crates/whcode-dev/src/bin/xtask/clean.rs:474`、`format_stamp` | 证据文件名 `clean-run-{秒级时间戳}.json`；2026-12-30 实跑 `download` 与 `script` 同秒互相覆盖 | 中 | 清理证据丢失，无法复核释放量 | **已修复**：`record_filename` 加 scope＋pid，新增单测覆盖同秒不冲突 |
| A31-06 | `crates/whcode-dev/src/bin/xtask/clean.rs:594`、`cache.rs:14` | 两处 `dir_size` 递归实现，深层目录树存在栈溢出风险且逻辑重复 | 中 | 缓存报告与清理健壮性 | **已修复**：`clean::dir_size` 改迭代栈；`cache.rs` 复用 `clean::dir_size`，删除重复实现 |
| A31-07 | `crates/whcode-dev/src/bin/xtask/setup_windows_llvm.rs:488` | 本机 TUNA 镜像对 `1.101.0-x86_64-pc-windows-gnullvm` 返回 404，`--print-env` 安装失败；而已装 `stable-x86_64-pc-windows-gnullvm` 的 `rustc -vV` 为 1.101.0 | 中 | Windows 前置命令在本机不可用，且导出的 `RUSTUP_TOOLCHAIN` 指向未安装工具链 | **已修复**：同宿主＋同版本等价复用，并将 `--print-env`／`GITHUB_ENV` 导出实际可用工具链名；新增 2 个纯函数单测，22/22 模块测试通过 |
| A31-08 | `crates/whcode-web/frontend/app.js:260`、`chat.js:1757` | SonarCloud `javascript:S8786` 2 条（尾随量词回溯风险） | 中 | 前端正则性能风险 | **已修复**：改为线性字符串循环（尾部路径分隔符与末尾 token 扫描），`frontend-budget` 达标 |
| A31-09 | `crates/whcode-web/frontend/chat.html:28,78` | SonarCloud `Web:S6850`（空标题不可访问）、`Web:InputWithoutLabelCheck`（隐藏文件输入无标签） | 中 | Web 无障碍缺陷 | **已修复**：空态标题加静态中文兜底文本；文件输入加 `aria-label` |
| A31-10 | `crates/whcode-dev/src/bin/xtask/web_cdp_common.rs:178,180` | SonarCloud `rust:S7493` 2 条：async 函数中同步 `create_dir_all`／`write` | 中 | 阻断 CDP 事件循环 | **已修复**：包入 `tokio::task::spawn_blocking`（复用既有 `rt-multi-thread`，不增依赖）；`--features web-cdp` clippy 通过 |
| A31-11 | `crates/` 下 94 个测试文件 | 约 150 处手写 `std::env::temp_dir()` 夹具，无作用域守卫（既往仅修 6 处） | 中 | 系统 TEMP 持续增长，触发 §7.2 阈值 200 | **已修复**：新增 `temp_dir_path`／`temp_file_path` 线程局部清理入口，迁移约 149 处夹具；生产路径经编译核验后保持不变 |
| A31-12 | `artifacts/whcode-deep-audit-2026-12-30.md:95-96` | 提交 `8b0eb26c` 的文件尾部误留 `EOF` 与 `echo "written"` 两行 | 中 | 审计证据文件被脚本残片污染 | **已修复**：删除两行 |
| A31-13 | `rust-toolchain.toml:27` | 注释仍写“实测值：待 1.101.0 本机安装后回填” | 中 | 事实漂移 | **已修复**：回填 `1.101.0 (4fe83d837 2026-12-22，LLVM 23.1.8)` |
| A31-14 | `docs/guides/standards-baseline.md:62,80` | 同表第 54 行记 `25051:2014`，第 80 行写“国际 25051:2021”，第 62 行标“当前 0.1.1” | 中 | 标准基线自相矛盾 | **已修复**：统一为 `25051:2014` 与 `0.1.2`；`standards-baseline` 门禁通过 |

### 3.3 低（Low）与如实登记

| ID | 位置 | 证据 | 影响与处置 |
|---|---|---|---|
| A31-15 | `specs/001-whcode-harness/checklist.md`、`specs/004-*` | 77 处旧 `.github/scripts/*.py` 与 20 余处未落盘规划文档引用（多为历史任务记录） | 历史账本不回写；现行治理文档 `AGENTS.md` §3 命令已全 Rust 化，`python-inventory` 为 0 |
| A31-16 | `Cargo.lock` | `cargo audit` 6 条 informational（5 条 unmaintained＋`lru 0.16.4` unsound，仅未启用 wgpu 可选链）；`cargo deny check` 四项 ok | ADR-148 已批准暂不替换并绑定复审触发；本批未改依赖决策 |
| A31-17 | `specs/006-whcode-full-self-audit/inventory/sa013-missing-checks.md` | 剩余 4 条：Check 517／518／555 与 ZC-023（到期 2027-06-30） | 本批实现 Check 555 的 ZCode 参照工装 `whcode-xtask reference-baseline`（元数据、7 组表面登记、commit 绑定与重采判定、单测 4 项）；**七组表面证据仍需真浏览器采集，Check 555／517／518／ZC-023 保持 `missing`，不伪造勾选**。后续批次（2026-12-31）推进：z.M.087（markdown 扩展块＋Web 行内图片与画廊＋代码块高亮）、z.M.088（Web 设置页二级导航与搜索）、z.M.130（Web 外观偏好与 GUI 全局字号缩放）、z.M.076（GUI/Web 消息重试）、z.M.075（Web 回到底部按钮）；Check 517 的“全局字号渲染缩放”Web/GUI 侧基本收口，mermaid 与配额面板仍登记缺口 |
| A31-18 | `local/` | 本机 `local/toolcache` 943 MiB、`local/dsh-src` 672 MiB、`local/zcode-src` 394 MiB 等未分类或考据数据 | 按 2026-12-31 决策保持原样，只报告不删；`clean --scope all` 仅清理可再生对象 |
| A31-19 | `crates/whcode-app/src/workspace_auth.rs:259`、`clean.rs` `TEMP_PREFIXES` | 生产回退把授权清单写入 `TEMP/workspace-auth/<hash>.json`（无 `whcode-` 前缀，不在 `clean` 扫描范围）；历次测试在 TEMP 累积 271 个文件且目录 ACL 被剥离，导致一次 `for_connection_maps_memory_and_file_workspaces` 失败 | 本机已恢复 ACL 并清理旧残留；**后续批次已修复**：临时回退改写到 `TEMP/whcode-workspace-auth/`（`TEMP_AUTH_DIR` 常量，`whcode-` 前缀由 `clean --scope temp` 覆盖），`clean` 的 `TEMP_PREFIXES` 追加旧版 `workspace-auth` 兼容前缀回收历史残留；测试 `for_connection_maps_memory_and_file_workspaces` 断言前缀、`scan_temp_matches_legacy_and_prefixed_workspace_auth` 覆盖新旧目录与无关目录不误删；生产用户配置目录 `AUTH_DIR` 口径未变 |
| A31-20 | 系统 TEMP 共享目录（如 `whcode-llm-cancel`、`whcode-check-release-*`） | 全量实清记录 `artifacts/clean-run-20261230-183837-all-18328.json`：106 项 13.30 GiB，删除 63 项、失败 0、**阻塞 43 项**（均为 ACL 为空的旧临时目录）；`whcode-llm-cancel` ACL 被剥离曾致 5 条 serve 测试失败 | 按 `AGENTS.md` §7.2 登记“阻塞”并注明原因，不反复重试；本机恢复 ACL 后 `whcode-bin` 231/231 通过。**根因归因（2026-12-31 复核）**：凭据夹具把 `token.json` 直接落在系统 TEMP 根上，`file_secret_write` 对父目录递归收紧 ACL，使 TEMP 及其历史临时目录权限异常；该夹具已在提交 `03946868` 改为独立子目录，根因已消除。`clean` 对 0 字节／不可读对象保留 blocked 分类，维持不重试口径 |

## 4. 缓存／构建／垃圾清理工程：目标、适用范围与验收标准

| 环节 | 优化目标 | 适用范围 | 验收标准（可复核命令／判据） | 状态 |
|---|---|---|---|---|
| 测试临时对象 | 消除手写夹具残留；不误删跨线程共享根 | 约 149 处测试夹具（17 crate＋tests） | `cargo test --locked --workspace -- --skip extreme_scale` 后 `clean --scope temp` 对象数 ≤200 且多为活跃窗口内新对象；`whcode-platform::testing` 与 `whcode_dev::testing` 单测全绿 | 已验证 |
| 构建产物（`target`） | 可归因、子项级清理、保护运行中可执行文件 | 根与所有 worktree 的 `target/` | `cache report --json` 字段稳定（schema_version=1），`clean --scope all` dry-run 列出对象／体积／受保护跳过 | 已验证 |
| 增量与缓存（`cache`） | Rust 增量、DuckDB 载荷、工具链缓存统一归因 | `target/*/incremental`、`vendor/duckdb/.cache`、`local/toolcache` | `cache.rs` 复用迭代 `dir_size`，`cache report`／`cache prune` dry-run 通过 | 已验证 |
| 工具链缓存（`toolchain`） | 旧版 llvm-mingw 可回收、当前锁定版本永不被删；前置命令兼容等价工具链 | `local/toolcache`、`local/toolchain`、TEMP `whcode-toolcache` | `setup-windows-llvm --print-env` rc=0 且导出实际可用工具链名；`setup_windows_llvm_module` 22/22 | 已验证 |
| 清理证据（`--record`） | 同秒多 scope 不互相覆盖；dry-run 默认 | `clean --apply --record` | `record_filename` 单测通过；实清产出 `artifacts/clean-run-<stamp>-<scope>-<pid>.json` | 已验证 |
| CI 缓存键与 action 版本 | 缓存键可归因、action 最新＋固定 SHA | 3 份主要工作流＋`.github/scripts/action-versions.json` | `workflows`、`check-actions`、`check-actions --online`、`test_duckdb_version_single_source` 全绿 | 已验证 |

## 5. 标准与开源规范对照

沿用 `docs/guides/standards-baseline.md` 单一事实源，本批对应：ISO/IEC/IEEE 12207:2026 与 GB/T 8566-2022（配置管理与维护过程：清理证据与 CI 运行号）、ISO/IEC/IEEE 29148:2018（判据与验证映射）、ISO/IEC 25010:2023（可维护性／可靠性／无障碍）、ISO/IEC/IEEE 15939:2017（采集口径与实测字节）、ISO/IEC/IEEE 15026-2:2022（声明—论据—证据链）、ISO 10007:2017（基线一致性）、SemVer 2.0.0／Keep a Changelog 1.1.0（变更登记）、Cargo Book《Build cache》（不缓存 `target/`）。未新增标准登记；`standards-baseline` 门禁通过。

## 6. 既往审计重审

- `artifacts/whcode-deep-audit-2026-12-30.md`：§6 所记“已执行清理与 ADR-148”事实成立，但文件尾部混入脚本残片（A31-12），已修正；其 §4 目标／范围／验收与本批口径一致。
- `docs/analysis/audit-2026-12-30-comprehensive.md`：AUD-05／06／07／08／16／17／18／19／20／21／22／25／26 逐条核对磁盘事实均真实闭环；AUD-13 的 CI 缓存键维度与 `env.DUCKDB_VERSION` 单一源契约仍成立；§6.3 第 4／5 条遗留（SonarCloud 12 条、check_release 夹具与同秒证据覆盖）本批全部收口；§6.3 第 1／2 条（SA-013、lru）按既定登记保留。
- `specs/006`（SA-001—SA-013）与 `specs/007`（SB-001—SB-018）：历史闭环项未回滚；SA-013 本批对 Check 555 工装作实质推进，其余保持 `missing` 与到期日 2027-06-30。

## 7. 验证与证据

### 7.1 本地验证（2026-12-31）

- `cargo fmt --all --check`：rc=0。
- `cargo clippy --locked --workspace --all-targets -- -D warnings`：rc=0（含 `--features web-cdp` 单独检查）。
- `cargo build --locked --workspace`：从零重建（先执行 `clean --scope all --apply`）rc=0。
- `cargo test --locked --workspace -- --skip extreme_scale`：rc=0（全量通过；`whcode-bin` 231、`whcode-store` 252、`whcode-web` 146、`whcode-dev` 含 `reference_baseline` 单测）。
- `cargo deny check`：advisories／bans／licenses／sources 四项 ok；`cargo audit --deny yanked`：漏洞 0、yanked 0、6 条 informational（与 ADR-148 一致）。
- 门禁：`counts`、`traceability`（001 与 004）、`knowing-first`、`eol`、`docs-style`、`i18n-po --check`、`workflows`、`check-actions`（离线／在线）、`arch-check`、`standards-baseline`、`adr-limits`、`python-inventory`、`toolchain-no-python`、`toolchain-llvm-only`、`frontend-budget`、`cache report --json` 全部 rc=0；`coherence --phase pre` counterexamples 0，`mid --independent` 分歧 0、反例 0，`end --strict` rc=0，`--ledger-check` 11 条合规。
- 清理实跑：`clean --scope all --apply --record` 回收 `target/` 55 项约 13.30 GiB 与 TEMP 8 项（证据 `artifacts/clean-run-20261230-183837-all-18328.json`，不入库）；TEMP 旧残留修复 ACL 后再次清理 110/110、阻塞 0（证据 `clean-run-20261230-193433-temp-33484.json`），余 2 项为生产 `whcode-llm-cancel` 与 `whcode-store` 共享测试根（预期保留）。
- 工具链兼容：`setup-windows-llvm --print-env` rc=0，导出实际可用工具链 `stable-x86_64-pc-windows-gnullvm`。
- 参照工装：`reference-baseline --check` rc=0（上游 commit 与 `82a618d4` 一致）；`--json` 产出七组 `unobserved` 元数据。
- 后续批次（2026-12-31）：A31-19／A31-20 收口（`workspace_auth` 临时回退改为 `TEMP/whcode-workspace-auth`＋`clean` 兼容前缀 `workspace-auth`；凭据夹具 ACL 异常归因回填）与 z.M.087 markdown 扩展块（GUI／Web／TUI 有序列表、引用块、GFM 表格、删除线）；`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --skip extreme_scale`、`arch-check`、`ui-matrix check`、`counts --spec 004`、`traceability --spec 004`、`coherence --phase pre --spec 004`、`docs-style`、`eol`、`frontend-budget`、`whcode4_parity` 全绿。
- 后续批次（2027-01-01）：z.M.088 GUI 侧收口（设置页二级导航 pills 与设置搜索输入，`settings_nav`／`settings_section_visible`，测试 `settings_sections_match_localized_headings`／`settings_section_visibility_follows_navigation_and_search`／`settings_navigation_updates_state_and_renders_panels`）；补齐 Web 文案缺失的 13 个 i18n 键并复用 2 个既有键（×16 套＋PO 同步）；`cargo fmt --all --check`、`cargo test -p whcode-gui -p whcode-domain`、`ui-matrix check`／`generate --apply`、`i18n-po --check` 通过。
- 后续批次（2027-01-01）：z.M.134 Web 侧收口（worktree 会话 cwd 相对路径按工作区根拼接展示，悬停按 cwd 经 `GET /api/workspace/status?path=` 查询只读 Git 快照；`resolve_workspace_subdir` 校验工作区内目录，越界／不存在／非目录 400；测试 `resolve_workspace_subdir_accepts_inside_and_rejects_escape`／`workspace_status_path_stays_within_workspace_root`）；`cargo fmt --all --check`、`cargo test -p whcode-app -p whcode-web`、`ui-matrix check`／`generate --apply`、`frontend-budget` 通过。

### 7.2 远端 CI

- 2027-01-01 回填（ADR-149 加固批次）：`platform-verification` `53108286149`（HEAD `9e057f89`）success，
  `build-release` `53102976357`（HEAD `362ad8b7`）success；amd64／arm64 CFG 函数表 7160／7113 项，
  符号 artifact 双架构归档成功，FreeBSD 硬门禁与交付 lane 均通过。逐轮失败与修复记录见
  ADR-149 §10 与 `artifacts/rust-toml-hardening-2027-01-01.txt` §7（ADR-037）。
