# 2026-12-30 全仓审计报告：去 hack、缓存／构建／垃圾清理工程治理与既往审计重审

- **审计日期**：2026-12-30
- **基线**：`main` 提交 `b8dc2224`（供应链 zbus／zvariant 修复已单独推送，CI run `52715152121` 全绿）之上的工作树（工作区目标版本 `0.1.2`，预发布 `v0.1.2-pre.1`）
- **范围**：代码（`crates/**`、`tests/**`）、构建与工具链配置（`Cargo.toml`、`Cargo.lock`、`architecture.toml`、`deny.toml`、`.cargo/config.toml`、`.github/workflows/**`、`.github/scripts/**`）、文档与账本（`AGENTS.md`、`CHANGELOG.md`、`README*.md`、`docs/**`、`specs/**`）、本机缓存与临时目录实况、既往自审（`specs/006`、`specs/007`、`docs/analysis/2026-11-28-*`、`artifacts/audit-report*` 声称项）
- **方法**：逐文件阅读＋命令行复算（`cargo tree`／`cargo metadata`／`cargo deny`／`cargo audit`／`whcode-xtask` 各门禁／`git worktree list`／`tasklist` 等）＋对本机磁盘实测（`%TEMP%`、`local/`、`target/`）＋对既往审计逐条对账磁盘事实。证据层级遵循 `AGENTS.md` §4.2：代码与命令实测优先，AI 摘要不作唯一证据。
- **约束**：不触碰用户工作区既有的未提交修改（`crates/whcode-app/src/goal.rs`、`crates/whcode-bin/src/store_source.rs` 在审计期间存在且未纳入本批提交）；不删除未授权数据。
- **关联治理件**：ADR-147（[cache-build-cleanup-governance](../adr/ADR-147-cache-build-cleanup-governance.md)）、ADR-109 修订记录、ADR-118 修订记录、主账本 FR-853／FR-854／T484／T485／Check 556／Check 557。

## 1. 结论总览

| 类别 | 发现数 | 本批已修复 | 待外部条件／后续排期 | 备注 |
|---|---:|---:|---:|---|
| 供应链与依赖安全 | 4 | 4 | 0 | zbus／zvariant 已在 `b8dc2224` 修复并远端验证；`deny.toml` 与 `Cargo.toml` 失实引用同批修复 |
| 缓存管理、构建管理与垃圾清理 | 13 | 12 | 1 | 余项为 CI 缓存键命中率与 ADR-109 §5.4 的持续观测（复审触发已绑定命令） |
| 测试资源与结构治理 | 9 | 9 | 0 | 6 处临时目录泄漏夹具、`Box::leak`、TUI 6500 行豁免、perf 门限、`#[path]` 绕行等 |
| 开源规范、标准与工程管理 | 5 | 5 | 0 | Cargo 元数据、CI 缓存键与 ADR-109 §2.3 对齐、验证证据落盘、文档同步 |
| 既往审计重审 | 6 | 4 | 2 | SA-013 的 4 条功能 Check（到期 2027-06-30）与 Dependabot PR #32 合并待用户确认 |

> 说明：上表“已修复”指代码／配置／文档改动已完成并通过本地与远端验证；远端 CI 证据已在 §6.2 回填（`platform-verification` run `52741969189` success、`codeql` run `52741672083` success、Code Scanning open=0），预发布 Release 证据在标签推送后回填 `release-checklist.md` §6.2 与本节。

## 2. 供应链与依赖安全

| 编号 | 位置与证据 | 严重程度 | 影响范围 | 修复建议与状态 |
|---|---|---|---|---|
| AUD-01 | `Cargo.lock`：`zbus 5.19.1`、`zbus 6.6.0`、`zvariant 5.15.1`；`cargo-deny check` 报 `RUSTSEC-2026-0740`／`RUSTSEC-2026-0741`（受影响区间 `zbus <5.19.2` 与 `6.0.0—<6.10.0`、`zvariant <5.15.2`，一手来源 OSV／RustSec advisory） | 高（`supply-chain` 门禁红灯） | 全锁文件；Linux 目标 `whcode-platform` 的 `keyring→secret-service→zbus` 链；全局 CI 红 | **已修复（`b8dc2224`）**：`zbus 5.19.1→5.19.2`、`6.6.0→6.11.0`、`zvariant 5.15.1→5.15.2`（`^5.15.2` 约束联动）；`deny.toml` `ignore` 保持空列表。远端 run `52715152121` 全绿 |
| AUD-02 | `deny.toml`、`Cargo.toml` 2026-12-30 注释引用 `artifacts/audit-report-2026-12-30.md`，但该文件在 git 历史与磁盘均不存在（`git log -- artifacts/audit-report-2026-12-30.md` 为空） | 中 | 审计证据可信度；后续复核被指向不存在的文件 | **已修复（`b8dc2224`）**：删除虚假引用，改为指向真实的 `artifacts/supply-chain-verify-2026-12-30.txt` |
| AUD-03 | 同注释称 `lru 0.16.4` 经 `iced→cryoglyph` “进入 GUI”；实测 `cargo tree --locked --target all -i lru@0.16.4` 不输出任何可达节点，Windows 构建树不含 `lru`／`cryoglyph`，仅作为未启用可选链写入 `Cargo.lock` | 中 | 误导风险接受范围判断 | **已修复（`b8dc2224`）**：改为准确表述（informational `unsound`、未启用可选链、`ratatui-core` 用 `lru 0.18.5` 已修复）并绑定复审触发 |
| AUD-04 | `AGENTS.md` 与 `deny.toml` 声称 `cargo audit` 为全锁文件权威扫描器，但 CI `supply-chain` 实际未安装／运行 `cargo audit` | 中 | 全锁文件 advisory（不可达节点）无人检查 | **已修复（`b8dc2224`）**：CI 增加固定版本 `cargo-audit 0.23.0` 与 `cargo audit --deny yanked`；本地实测漏洞 0、yanked 0 |

## 3. 缓存管理、构建管理与垃圾清理

| 编号 | 位置与证据 | 严重程度 | 影响范围 | 修复建议与状态 |
|---|---|---|---|---|
| AUD-05 | `clean.rs` 原 202—214 行：`--apply` 且 scope 含 `target` 时，`BUILD_PROCESS_NAMES` 含 `cargo.exe` 即拒绝；而 `AGENTS.md` §3 推荐 `cargo run ... clean --scope target --apply`，父进程 `cargo.exe` 必然存在，标准调用必拒；提示“稍后重试”构成死循环 | 高 | 文档推荐清理路径全部失效；垃圾只增不减 | **已修复**：活跃编译保护改为只认 `rustc.exe`／`rustdoc.exe`／`cargo-clippy.exe`／`clippy-driver.exe`，提示补充 `--ignore-active` 选项 |
| AUD-06 | `cache.rs` 原 85—101 行：`cache prune --apply` 在 `cargo run` 下发现 exe 位于 `target/` 即返回退出码 2 并拒绝 | 高 | `cache prune --apply` 文档命令失效 | **已修复**：不再拒绝；在 `target/` 内改走 `clean --scope target` 子项级清理并保留运行中的可执行文件（不复制自身、不启动动态路径进程） |
| AUD-07 | `clean.rs` 原 `cache` scope 只扫 `__pycache__/` 与 `*.pyc`；全仓 `whcode-xtask python-inventory` 跟踪 Python 文件为 0，`cache` scope 等价空转；不覆盖 Rust 增量缓存、DuckDB 载荷缓存、工具链缓存 | 高 | 用户要求的“缓存管理”没有可作用对象 | **已修复**：`cache` scope 纳入 `target/*/incremental`（仅单查 `--scope cache` 时纳入，避免与 `all` 重复计数）；`toolchain` scope 回收旧版 llvm-mingw；`cache report` 输出 target／debug／release／incremental／DuckDB 缓存／工具链缓存体积并支持 `--json` |
| AUD-08 | 默认 llvm-mingw 缓存目录在 `setup_windows_llvm.rs` 原 277 行硬编码为系统 TEMP `whcode-toolcache`；本机实际工具链却分布在 `local/toolcache`（含旧版 `20261104` 目录与 zip）与 `local/toolchain`（旧版 `20261104`） | 高 | 缓存位置分裂且落系统 TEMP，跨清理与活跃保护冲突，旧版本 1.58 GiB 长期滞留 | **已修复**：默认目录改为仓库内 `local/toolcache`（`--cache-dir`＞`WHCODE_TOOLCACHE`＞默认；CI 显式导出 runner 临时目录不受影响）；`toolchain` scope 实跑 dry-run 识别 3 个 `20261104` 条目（1.58 GiB）并保护当前 `20261215` |
| AUD-09 | `clean.rs` 原 `TEMP_KEEP_ALWAYS` 以“工具链不可重建”为由永久豁免 `whcode-toolcache`；实际可从官方 release 加 SHA256 重新下载（本机实测 `20261215` 下载＋双因子校验通过） | 中 | 旧版工具链长期占空间无回收手段 | **已修复**：`temp` 仍保护整目录避免误删当前版本，但 `toolchain` scope 按版本选择性回收旧版本；注释改正为事实口径 |
| AUD-10 | 系统 TEMP 下 `whcode-*`／`wt-probe-*` 实测 1935 个（1—24 小时内有新增），超 `AGENTS.md` §7.2 阈值 200 近 10 倍；根因是 6 处测试夹具手写临时目录无 Drop 清理（见 AUD-19） | 高 | 宿主机临时目录占用约 1 GiB、且持续增长 | **已修复根因（AUD-19）**；本机安全范围实清在 CI 绿后执行（`clean --scope temp --apply --record`，实测待回填 §6） |
| AUD-11 | `clean.rs` 原报错前缀与用法自称 `clean.py`；模块注释多处“对齐 clean.py”；`xtask.rs:30` 称“未迁移的 Python 门禁仍在 `.github/scripts/**`”，实际 `.github/scripts` 无 `.py`（与 `python-inventory` 为 0 矛盾） | 中 | 事实漂移，误导维护者 | **已修复**：改为 `whcode-xtask clean`；注释与 `xtask/main.rs` 文档同步更正 |
| AUD-12 | `clean.rs` `--scope local` 归并到 `scope_name = "script"`；分组打印硬编码数组缺动态覆盖，新增 scope 易漏打印；`build-release-*` 旧归档不匹配既有删除模式 | 中 | 输出与用户输入不一致，旧归档无法回收 | **已修复**：`--scope` 取值补 `toolchain`；分组改为已知顺序＋动态补齐实际 scope；`DOWNLOAD_DELETE_PATTERNS` 增加 `build-release-*`；`--scope local` 保留兼容别名语义 |
| AUD-13 | `platform-verification.yml` Cargo 缓存键仅 `cargo-<lane>-hash(Cargo.lock, rust-toolchain.toml)`，缺 `runner.os`、目标通道、`rustc -Vv` 哈希、配置哈希；`build-release.yml` 完全没有缓存；`supply-chain` 每次从源码编译 `cargo-deny` 与 `cargo-audit`（约 5 分钟）；DuckDB 缓存键在多处写死 `duckdb-2.0.1-payload` | 中 | 与 ADR-109 §2.3 承诺不一致；跨环境误命中/重复下载；版本升级需改多处字面量 | **已修复**：三份工作流键含 `runner.os`＋安装锁定工具链后的 `rustc -Vv` 哈希＋`Cargo.lock`／`rust-toolchain.toml`／`.cargo/config.toml` 哈希；`build-release.yml` 接入 LLVM 工具链、DuckDB、Cargo 三类缓存；`supply-chain` 缓存扫描器二进制（固定版本键、命中跳过编译）；DuckDB 缓存键统一引用顶层 `env.DUCKDB_VERSION`；继续不缓存 `target/`（ADR-082 §5） |
| AUD-14 | `local/` 355 项约 3.18 GiB，多类旧归档/日志未在默认清理规则内；`universal` 未分类杂项目录性质需确认，不可擅自删除 | 中 | 磁盘占用归因困难 | **部分修复**：补齐 `build-release-*` 等可再生产物模式；未分类目录只报告不删；是否继续收缩由用户授权边界决定（本批按用户批准的安全范围执行） |
| AUD-15 | `clean --record` 未区分“删除失败”与“受保护跳过”，运行中 `target/` 子项会被记成普通条目 | 低 | 证据口径不够精确 | **已修复**：`protected_skipped` 单独计数并进入人类输出与 `--json`；`--record` 保持既有 schema 兼容 |
| AUD-16 | `clean` 选项硬编码，无法在不改代码的情况下调整保留/删除规则与缓存根 | 中 | 违反“可由自身提供的能力解耦为选项”的要求 | **已修复**：新增 `--cache-dir`、`--policy-file`（`keep`／`delete-local`／`delete-download`／`temp-prefix` 行式规则）、`--max-age-days`、`--json`、`--ignore-active`，默认值兼容旧行为 |
| AUD-17 | 缓存与构建复用：`whcode-dev` 仅两个 bin 各自持有 DuckDB 逻辑与 `util`；CI 与脚本无法结构化读取版本信息 | 低 | 工具链信息分散，缓存键需手抄版本 | **已修复**：共享库 `whcode_dev` 提供 `build_info`（版本常量、`BuildInfo`、`build-info --json`）、`duckdb_fetch`（`fetch-duckdb` 双入口）；`setup_windows_llvm` 重导出 `LLVM_MINGW_VERSION` 且缓存目录解析委派 `build_info` |

## 4. 测试资源、结构与既往门禁放宽

| 编号 | 位置与证据 | 严重程度 | 影响范围 | 修复建议与状态 |
|---|---|---|---|---|
| AUD-18 | `whcode-tui/src/lib.rs` 达 6390 行，靠 `architecture.toml` `[[crate]] whcode-tui` `max_file_lines = 6500` 覆盖全局 6000 上限（无到期门禁） | 高 | 源文件失控，门禁被个案放宽 | **已修复**：内联 `#[cfg(test)] mod tests` 移至同目录 `src/tests.rs`（相对路径不变），`lib.rs` 降至 3849 行；删除 6500 覆盖；`arch-check` 重新通过 |
| AUD-19 | 6 处测试夹具手写临时目录无 Drop 清理（实测贡献 1935 个 TEMP 残留）：`webhooks.rs` `workspace_with`、`maintenance.rs` `temp_file`、`turn/tests.rs` `whcode-turn-test-*`、`turn/subagent_tests.rs` `whcode-sub-test-*`（另含 `Box::leak`）、`whcode-platform/src/host.rs` `whcode-host-test-*`、`whcode-bin/src/cui_dispatch.rs` `whcode-cui-dispatch-*` | 高 | 宿主机不明垃圾持续累积；`Box::leak` 违反内存纪律 | **已修复**：新增 `whcode-platform::testing::TempDir`（`test-support` 特性默认关闭、零新增外部依赖、Drop 自动回收含 panic 展开、Windows 退避重试、命名强制 `whcode-` 前缀、根可由 `WHCODE_TEST_TMP_ROOT`／`new_in` 覆盖），6 处夹具与 `file_index` 全部迁移 |
| AUD-20 | `file_index.rs` perf 测试门限由原 `4 倍＋250 ms` 放宽到 `10 倍＋1000 ms`（3 轮取最小值），以注释解释并发假失败但未改隔离测量方法 | 中 | 性能回归被门限放宽掩盖 | **已修复**：改为预热后 5 轮交替顺序取中位数，上界收紧为 `6 倍＋400 ms`；实测中位数 `serial=7ms`、`bounded=2ms`（夹具规模下余量充足）；连续两次独立执行通过 |
| AUD-21 | `xtask` 布局：`src/bin/xtask.rs` 通过 40 余条 `#[path = "xtask/..."]` 引用子模块；`util.rs` 以同一 `#[path]` 被 5 个子模块重复编译，并需 `#[allow(clippy::duplicate_mod)]` | 中 | 违反标准 Cargo 布局，维护与编译冗余 | **已修复**：迁移为 `src/bin/xtask/main.rs`，删除全部 `#[path = "xtask/..."]`；`util` 由共享库 `whcode_dev` 导出；`arch_check` 根识别支持 `src/bin/*/main.rs`；`architecture.toml` 同步 |
| AUD-22 | `package_windows.rs:1502` 单测写死 `assert_eq!(version, "0.1.1")`，版本升级即红 | 中 | 硬编码导致每次发版需改测试 | **已修复**：改为 `env!("CARGO_PKG_VERSION")` 动态对照，并新增合成清单夹具测试解析规则（workspace 继承与显式版本两路径） |
| AUD-23 | 以往“放宽门禁换绿”隐患：`architecture.toml` 6500 覆盖、perf 阈值放宽、容量/门限调整缺到期机制 | 中 | 门禁形同虚设 | **已修复**：本批恢复 6000 行上限与更紧 perf 阈值；ADR-147 §5 绑定复审命令与判定规则 |
| AUD-24 | `whcode-gui` 与部分 crate 依赖 `lru`／`cryoglyph` 可选链的锁文件存在性（见 AUD-03）；无额外处理 | 低 | 无构建影响 | 登记；复审触发绑定 `iced`／`cryoglyph` 发布支持 `lru>=0.18.2` 时升级 |
| AUD-25 | `tests/contract/test_duckdb_version_single_source.rs:23` 读取 `crates/whcode-dev/src/main.rs` 检查版本常量；工作流缺单一源 env | 中 | 结构抽取后单一源契约失锚 | **已修复**：改读 `crates/whcode-dev/src/build_info.rs`（`const DUCKDB_VERSION: &str = "2.0.1";` 仍在）；新增断言：三份工作流必须声明顶层 `DUCKDB_VERSION: "2.0.1"`、缓存键必须使用 `duckdb-${{ env.DUCKDB_VERSION }}-payload` 且不得残留写死字面量 |
| AUD-26 | `README.md`／`README.en.md` 仅写 `0.1.1`；`docs/guides/release-checklist.md` 版本检查命令写死 `0.1.1`；`package_windows` 测试与 `Cargo.toml` 版本联动缺失；`Cargo.toml` 缺 `repository` 元数据 | 中 | 发版文档/元数据漂移 | **已修复**：`[workspace.package]` 升 `0.1.2` 并补 `repository`（全部成员 crate 与 tests 清单继承，消除 Cargo 未使用字段告警）；README 中英同步预发布线；release-checklist 版本检查动态化；`Cargo.lock` 仅工作区成员版本更新为 `0.1.2` |

## 5. 既往审计重审（006／007／T480／SA-013）

| 编号 | 对象与证据 | 结论 | 处置 |
|---|---|---|---|
| AUD-27 | `specs/006-whcode-full-self-audit`（SA-001—SA-013）与 `specs/007-whcode-full-self-audit-2`（SB-001—SB-018）台账 | 大部分已真实闭环：逐条核对 `CONTRIBUTING` Python 句、`SECURITY`／`README` 发布状态、`missing_docs` 15 个 lib crate、DuckDB MIT 许可随包（`package_windows.rs` `DOC_FILES` 含 `THIRD-PARTY-LICENSES.md`）、`tui.md` 七视图、`cui-manual` 退役命令、`error_banner.rs` 品牌口径、`coherence/counterexamples.md` 11 条全部 closed、`project-status.md` 已标过期不得引用等，均与磁盘事实一致 | 无需回滚；保留为历史证据 |
| AUD-28 | 2026-12-30 `0a586720`／`7a4996d3`／`22328be1` 等提交的“注释半成品接线”与“放宽门限” | 终端面板接线在当前 HEAD 已恢复为活跃代码（`lib.rs` `toggle_terminal`／`drain_terminal`／`terminal_render` 等及单测存在），不存在遗留死脚手架；但 6500 行覆盖与 perf `10x+1000ms` 仍生效 | 已在本批收口（AUD-18、AUD-20、AUD-23） |
| AUD-29 | 供应链红灯的既往口径（`deny.toml`／`Cargo.toml` 注释、`artifacts/audit-report-2026-12-30.md` 引用） | 发现虚假证据引用与风险接受范围失实（AUD-02、AUD-03）；`lru` informational 提示实质为未启用可选链，不构成构建影响 | 已随 `b8dc2224` 与 ADR-147 修正并留真实证据 |
| AUD-30 | `specs/006-whcode-full-self-audit/inventory/sa013-missing-checks.md` 未完成 Check（001 Check 517／518／555 与 004 ZC-023），到期日 2027-06-30 | 属未完成产品功能缺口，非本批代码修复范围；未到期，不伪造勾选 | 如实保持未勾选并登记；复审触发按原登记 |
| AUD-31 | 远端开放 PR：Dependabot #33（`getrandom 0.4.4`）检查全绿；#32（`xcap 0.10.2→0.11.0`）原 3 项失败为旧主干红（`zbus` advisory 与 `chat_page` 测试，主干已修复） | #33 可安全合并；#32 需 rebase 后续跑，合并前需确认 | **已闭环**：#33 合并为 `08860c0c`（2026-12-30T11:01:59Z）；#32 触发 rebase 后 CI 全绿，并由 ykla 合并为 `c8788653`；本批已 rebase 到含两笔升级的 `origin/main` 并复跑扫描 |
| AUD-32 | 远端主分支 2026-12-30 审计后补的遗留项：`b8dc2224` 已使 `platform-verification` run `52715152121` 全 job 绿、`codeql` run `52715151970` 绿、Code Scanning open=0 | 已闭环 | 本批新增改动推送后再次核对（见 §6） |

## 6. 验证与回填

### 6.1 本地验证（2026-12-30）

- `whcode-xtask counts`：`FR=232 tasks=485 checks=557`，证据态计数一致（rc=0）。
- `whcode-xtask traceability`：无断链（rc=0）；`knowing-first`、`adr-limits`（85 份 ADR）、`standards-baseline`、`docs-style`、`eol`、`workflows`、`check-actions`、`toolchain-no-python`、`toolchain-llvm-only` 全部 rc=0。
- `coherence --phase pre`：`counterexample=0`；`coherence --phase mid --independent`：独立路径 2、分歧 0、反例 0。
- `cargo test --locked -p whcode-dev`：全部通过（`whcode-xtask` 主二进制单测 188 项含新增 policy 优先级与去重测试、模块集成测试 21 项、共享库 `build_info` 6 项）。
- `cargo test --locked -p whcode-tests --test layering --test layout --test duckdb_version_single_source`：全部通过（6＋6＋1）。
- 重放 `origin/main`（合并 `xcap 0.11.0`／`getrandom 0.4.4`）后：`cargo metadata --locked` rc=0；`cargo check --locked -p whcode-mcp`、`cargo test --locked -p whcode-dev --lib --bins`、契约测试全部通过；`cargo deny check` 四项 ok；`cargo audit --db local/advisory-db --no-fetch --deny yanked` 退出 0（漏洞 0、yanked 0；仅 6 条 informational：unmaintained 5 条与 `lru 0.16.4` unsound 1 条）。
- `whcode-xtask arch-check`：通过（`whcode-tui/src/lib.rs` 3849 行 ≤6000，无行数覆写；`whcode-dev` 三根与分层登记一致）。
- 测试资源：`whcode-platform` 63 项（含／不含 `test-support`）、`whcode-app` 71 项、`whcode-bin cui_dispatch` 42 项、`whcode-tui` 库测试全过；`file_index` perf 测试中位数 `serial=7ms`／`bounded=2ms`，连续执行通过。
- 新命令冒烟：`build-info --json` 输出六字段；`cache report`（文本／`--json`）归因 `target` 23.13 GiB、`incremental` 6.72 GiB、DuckDB 缓存 64.65 MiB、工具链缓存 1.76 GiB＋718.23 MiB；`cache prune` dry-run；`clean --scope toolchain` dry-run 识别 3 个 `20261104` 条目（1.58 GiB）且不列 `20261215`；`clean --scope temp --json` 识别 1913—1935 项；`clean --scope target` dry-run 保护当前可执行文件（`protected_skipped=1`）；`clean --scope all --json` 去重后 78 项、`protected_skipped=1`、分组自洽；新旧 `fetch-duckdb --check` 双入口通过。
- 构建与质量门禁：`cargo fmt --all --check` rc=0；`cargo clippy --workspace --all-targets -- -D warnings` rc=0；`cargo build --locked --workspace` rc=0；`cargo test --locked --workspace -- --skip extreme_scale` rc=0（`FAILURE SUMMARY: 0`）。
- 本地发布构建与安装验证：`cargo build --release --locked -p whcode-bin` rc=0；`whcode-xtask package-windows --verify --record artifacts/install-verify-windows-amd64.txt` 产出 `whcode-0.1.2-windows-amd64.zip` 34,896,819 B（sha256 `812320c65c9de2052e74e6907414fa289a3bf98258663050634775ccd5ebba1b`），`--version`／`doctor --json`／`db stats --json` 三条外部安装验证退出 0，临时工作区库文件 798,720 B。
- 本机安全范围实清（2026-12-30T11:36Z，`--apply --record`）：`temp` 1935 项／1,093,536,647 B 删除，失败 0、阻塞 0，TEMP `whcode-*` 计数 1947→12（余量为刚生成的测试夹具，≤200 阈值）；`toolchain` 3 项／1,697,277,796 B 删除（旧版 `20261104` 目录与 zip，当前 `20261215` 保留）；`download` 33 项／0.16 GiB（`build-release-43977263276`、`audit-006`、`ci-*` 归档与日志）；`script` 12 项日志删除并以 `--policy-file keep verify_*.py` 保护用户脚本（政策优先级实测生效）；`local/` 4189.9→2402.1 MiB。

### 6.2 远端 CI 与预发布

- `platform-verification`：run `52741969189`（`workflow_dispatch`，commit `8abff24f`，2026-12-30T11:37:35Z 创建、12:15:09Z 完成）**run 级 success**——`contract-tests`、`supply-chain`（含新增固定版本 `cargo-audit 0.23.0` 与扫描器二进制缓存）、`measurements`、`platform-windows`、`platform-windows-arm64`、`platform-freebsd`（硬门禁）、`platform-openbsd`、`platform-dragonfly` 全部 success；`triage`／`docs-gates` 依事件条件 skipped。说明：同提交 push 运行因旧提交 `08860c0c` 的 FreeBSD VM 作业长时间占用并发组而保持 pending，故以独立并发组的 `workflow_dispatch` 对同一 commit 取得完整矩阵证据，符合 ADR-037“以 GitHub Actions 日志与 artifact 为准”。
- `codeql`：run `52741672083`（push，commit `8abff24f`，11:35:42Z→12:14:04Z）**success**（`analyze-rust`／`analyze-javascript`／`analyze-actions` 全 success）；Code Scanning open 告警 **0**（2026-12-30 复核）。
- 预发布标签与 Release：annotated 标签 `v0.1.2-pre.1` 指向提交 `35670f33`（2026-12-30T12:19:30Z 推送）；`build-release` run `52748566276`（2026-12-30T12:19:30Z 创建、12:48:32Z 完成）**run 级 success**，`package-amd64-debug`、`package-amd64-release`、`package-arm64-release`、`package-freebsd-amd64-release`、`release` 五 job 全部 success。GitHub Release `v0.1.2-pre.1` 为预发布（`isPrerelease=true`，发布于 2026-12-30T12:48:14Z，https://github.com/FreeBSD-Ask/whcode/releases/tag/v0.1.2-pre.1），六件资产：`whcode-0.1.2-windows-amd64.zip` 34,892,304 B（sha256 `eb649a0ae3f4e7928ca1c9e1e4608bd454f9198bb71bd6e3f4e3f288da792ccd`）、`whcode-0.1.2-windows-arm64.zip` 32,787,319 B（sha256 `8a78326a744126244d274409d2cc40a0c3e222c165ad40931aa77ec00d37af99`）、`whcode-0.1.2-freebsd-amd64.tar.gz` 40,720,195 B（sha256 `9c3d6c03f46c6af21099572eed72dded4141ba83c50e1811a18793ee4d822eda`）及三份 `.sha256` sidecar；sidecar 文本与资产摘要一致。CI 产出的 amd64 zip 与本机 `artifacts/install-verify-windows-amd64.txt` 属不同构建环境，字节流与 sha256 不同，二者不混用（口径同 v0.1.1 记录）。
- 本机清理证据：`artifacts/clean-run-20261230-113630.json`（temp）、`113633.json`（toolchain）、`113635.json`（script；download 与 script 同秒启动时后写覆盖前者，见 §6.3 第 5 条）；按 2026-12-08 决定不入库，统计已摘录于 §6.1。

### 6.3 遗留与待确认

1. Dependabot：#33（`getrandom 0.4.4`）合并为 `08860c0c`；#32（`xcap 0.11.0`）rebase 后 CI 全绿，由 ykla 合并为 `c8788653`；两笔依赖升级已包含在本批 rebase 后的 `origin/main` 并通过 `cargo-deny`／`cargo-audit`。
2. `SA-013` 四条目（到期 2027-06-30，产品功能缺口未到期）与 `lru 0.16.4` informational 提示（未启用可选链，触发条件见 `deny.toml`）。
3. 本批排斥在工作提交之外的既有未提交文件：`crates/whcode-app/src/goal.rs`、`crates/whcode-bin/src/store_source.rs`（严格保持未纳入本批任何提交）。
4. SonarCloud 新代码质量门在既往提交（`b8dc2224`、`c8788653`）与当前提交均为 failure，12 条问题全部位于既有前端 `crates/whcode-web/frontend/{chat.js,app.js,chat.html}` 与 `crates/whcode-dev/src/bin/xtask/web_cdp_common.rs`（非本批触碰文件）；登记为存量技术债，建议另立单修复，不以此改写 Code Scanning 零告警口径。
5. 残留 12 个新鲜临时目录 `whcode-check-release-*` 由 `check_release` 单测夹具生成（活跃窗口内受保护，≤200 阈值），建议后续迁移至 `TempDir` 守卫；`clean --record` 文件名精度到秒，同秒多命令会互相覆盖（本次 `download` 记录被 `script` 覆盖），建议后续加入进程号或子秒后缀。
6. 工作区未提交文件的处理边界见第 3 条，保持原样。

## 7. 缓存、构建产物与垃圾清理机制的优化目标、适用范围与验收标准

| 环节 | 优化目标 | 适用范围 | 验收标准（可复核命令／判据） |
|---|---|---|---|
| 临时产物（`temp`） | 消除测试夹具持续泄漏；按活跃窗口保护正在使用对象 | 系统 TEMP 下 `whcode-*`、`wt-probe-*`（以 `TEMP_PREFIXES` 与 `--policy-file temp-prefix` 为准） | 守卫落下后运行 `whcode-xtask clean --scope temp` 识别对象数随测试结束趋稳；`clean --scope temp --apply --record` 后计数 ≤200；`cargo test -p whcode-platform --features test-support testing` 通过 |
| 构建产物（`target`） | 子项级可回收、运行中工具不阻断清理、记录受保护跳过 | 仓库根与 `git worktree list` 各工作树 `target/` | `clean --scope target --apply` 返回 0 且不误判 `cargo.exe`；可执行文件计入 `protected_skipped`；`cache report --json` 含 `target_bytes`／`debug_bytes`／`release_bytes`／`incremental_bytes` |
| 增量与缓存（`cache`） | Rust 增量、DuckDB 载荷缓存与历史 pycache 兜底可归因 | `target/*/incremental`（仅 `--scope cache` 单查纳入）、`vendor/duckdb/.cache`（报告）、`__pycache__`／`*.pyc`（兜底） | `cache report --json` 字段完整且与实测字节一致；`clean --scope cache` dry-run 列出增量目录且 `--max-age-days` 可调年龄窗口 |
| 工具链缓存（`toolchain`） | 旧版本回收但永不误删当前锁定版本；默认目录落仓库内 | `local/toolcache`、`local/toolchain`、TEMP `whcode-toolcache` 中 `llvm-mingw-*` | `clean --scope toolchain` 不含 `LLVM_MINGW_VERSION`；`setup-windows-llvm --selftest` 与 `resolve_cache_dir` 单测通过；`WHCODE_TOOLCACHE` 与 `--cache-dir` 优先级单测通过 |
| 本地下载与日志（`download`／`script`） | 可再生产物自动匹配，凭据与考据数据白名单优先 | `local/` 下 `duckdb-cli-*`、`release-*`、`build-release-*`、`ci-*`、`audit*`、压缩包、一次性脚本与 `*.log` | `clean --scope download`／`script` dry-run 命中旧目录且白名单（`sensenova.env`、`dsh-src` 等）必留；`--policy-file` 可扩展到 `keep`／`delete-*` 规则 |
| CI 缓存与构建管理 | 键可归因、跨环境不误命中、不缓存 `target/`、扫描器二进制免重复编译、版本单一源 | `.github/workflows/platform-verification*.yml`、`build-release.yml` | Cargo 缓存键含 `runner.os`、`rustc -Vv` 哈希与配置哈希；DuckDB 键用 `env.DUCKDB_VERSION`；`test_duckdb_version_single_source` 通过；`workflows`／`check-actions` 门禁通过 |
| 垃圾清理证据 | dry-run 默认、显式 `--apply`、结构化输出、可追溯留证 | `clean`、`cache` 全部执行路径 | `--json` 字段固定（`schema_version: 1`、`items`、`skipped_active`、`protected_skipped`、`bytes_total`、`bytes_freed`、`by_scope`、`failures`、`blocked`）；`--record` 落 `artifacts/clean-run-*.json`；单测覆盖参数解析、策略文件、工具链保护、target 保护与 JSON 形状 |

## 8. 标准与开源规范对照（现行登记口径）

- **ISO/IEC/IEEE 12207:2026 与 GB/T 8566-2022**：本批清理与缓存治理对应配置管理、发布与维护过程；以 `clean --record` 证据与 CI 运行号作为过程记录，旧过程证据不重写。
- **ISO/IEC/IEEE 29148:2018**：新增 FR-853／FR-854 均带判据与证据映射（主账本三方追溯）。
- **ISO/IEC 25010:2023**：可维护性（去 `#[path]` 绕行、拆 6500 行文件）、可靠性（RAII 回收）、安全性（不复制自身、不写死路径）。
- **ISO/IEC/IEEE 15939:2017**：清理与性能测量给出采集口径（`--json` 字段、中位数 5 轮、实测字节）。
- **ISO/IEC/IEEE 15026-2:2022**：声明（ADR-147）—论据（审计报告）—证据（验证记录与 CI）三段链完整，虚假证据引用已清除。
- **ISO 10007:2017／IEEE 828（已停用）**：配置基线以 `Cargo.lock`、`architecture.toml`、工作流缓存键与 `architecture.toml` 豁免表为准，本批无新增豁免。
- **SemVer 2.0.0／Keep a Changelog 1.1.0**：`0.1.2` 与 `v0.1.2-pre.1` 遵循预发布语法与 CHANGELOG 快照节。
- **SPDX 3.0.1**：许可声明与第三方许可文件继续随包分发（`package_windows.rs` `DOC_FILES` 保持不变）。
- **Cargo Book《Profiles》《Build cache》**：`line-tables-only` dev、release 去符号、不缓存 `target/` 维持不变；CI 缓存维度补齐。
