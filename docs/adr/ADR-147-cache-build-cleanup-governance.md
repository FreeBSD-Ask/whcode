# ADR-147：构建缓存、依赖产物与垃圾清理治理及测试临时资源 RAII

- **状态**：已批准（2026-12-30，用户对本轮审计 7 项关键取舍逐项确认后批准）
- **关联**：FR-853、FR-854、T484、T485、Check 556、Check 557；ADR-109（构建体积与清理，部分条款由本 ADR 修订）、ADR-118（llvm-mingw 缓存目录，部分条款修订）、ADR-082（CI 缓存单键 >2 GB 撤回约束）、ADR-106／ADR-109（并行与工具链 Rust-only）、NFR-215／NFR-226；审计报告 `docs/analysis/audit-2026-12-30-comprehensive.md`。
- **适用标准**（据 `docs/guides/standards-baseline.md` 现行登记）：ISO/IEC/IEEE 12207:2026（配置管理、发布与维护过程；GB/T 8566-2022 双轨参照其对应的 2017 技术内容）、ISO/IEC/IEEE 29148:2018（需求可判定）、ISO/IEC 25010:2023（可靠性／可维护性／安全性质量特性）、ISO/IEC/IEEE 15939:2017（测量与门禁指标）、ISO/IEC/IEEE 15026-2:2022（声明—论据—证据保障链）、ISO 10007:2017（配置管理，替代已停用的 IEEE 828）、SemVer 2.0.0、Keep a Changelog 1.1.0、SPDX 3.0.1、Cargo Book《Profiles》《Build cache》。

## 0. 任务认知卡（知难行易）

- 方向：让构建缓存、依赖载荷缓存与临时产物“可归因、可选项、可回收且不误删”，先从证据确认用户真实意图（降垃圾、去 hack、向后兼容、部署可验证），再选实现手段。
- 目标：旧清理与缓存命令在按文档方式调用时可用且输出真实信号；测试临时目录退出即回收；CI 缓存键与缓存对象符合既定约束；消除既往放宽门限与工具布局绕行。
- 用户意图：不接受“表面绿、磁盘垃圾照旧”“写死路径硬凑绿”“为修好测试就放宽门限”。
- 判据：本地与 GitHub Actions 实测命令及退出码、TEMP 残留计数回到阈值内、预发布 Release 六件资产与 SHA256 一致。
- 非目标：不清理用户未授权的外源杂项目录与凭据/考据数据；不改产品功能行为；不改写历史证据；不触碰工作区未提交的并行修改；SA-013 的 4 条产品功能缺口 Check 不在本批强行收口。

## 1. 背景与证据（过去来源、现在证据、将来失效条件）

2026-12-30 核验发现（精确位置与复现证据见 `docs/analysis/audit-2026-12-30-comprehensive.md`）：

1. `clean.rs` 在 `--apply` 且 `scope` 含 `target` 时检测到任意 `cargo.exe` 即拒绝（`clean.rs` 原 202—214 行），而 `AGENTS.md` 推荐经 `cargo run ... clean --apply` 调用，父进程 `cargo.exe` 必然存在，导致该标准调用方式必拒；报错提示“稍后重试”属死循环指引。`cache.rs` 在自身可执行文件位于 `target/` 时直接退出码 2。
2. `clean.rs` 的 `cache` scope 只扫 `__pycache__` 与 `*.pyc`（全仓 Python 脚本已为 0），不覆盖 Rust 增量缓存、DuckDB 归档缓存或工具链缓存；`local/` 下大量旧构建归档与旧版工具链不匹配既有删除模式。
3. `setup-windows-llvm` 默认把工具链装进系统 TEMP（`whcode-toolcache`），本机实际却散在 `local/toolcache`（含旧版 20261104）与 `local/toolchain`（旧版 20261104），无版本回收策略；旧代码以“不可重建”为由永久豁免 `whcode-toolcache`，与该工具本身可从官方 release 加 SHA256 重下的事实矛盾。
4. 测试夹具在 6 个位置手写 `temp_dir().join(...)` 后不清理，实测使系统 TEMP 下 `whcode-*`／`wt-probe-*` 达 1935 个（AGENTS.md 阈值为 200）。
5. CI Cargo 缓存键未含目标三元组与通道 feature 维度，不符合 ADR-109 §2.3 文本；`build-release.yml` 无缓存；`supply-chain` 每次从源码编译 `cargo-deny` 与 `cargo-audit`；DuckDB 版本 `2.0.1` 在多条缓存键里重复硬编码。
6. `whcode-tui/src/lib.rs` 达 6390 行，靠 `architecture.toml` 中无到期机制的 `max_file_lines = 6500` 豁免；`file_index.rs` perf 测试门限放宽为 `10 倍＋1000 ms`；`xtask.rs` 使用 40 余条 `#[path = "xtask/..."]` 绕行非标准布局，并有 `#[path = "../../util.rs"] mod util;` 在 5 个子模块重复编译。
7. `package_windows.rs` 单测写死 `assert_eq!(version, "0.1.1")`，版本升级即被硬编码绊倒；`deny.toml`／`Cargo.toml` 曾引用从未存在或提交的 `artifacts/audit-report-2026-12-30.md`（该引用已在 `b8dc2224` 更正）。

## 2. 决策

1. **统一清理与缓存引擎（保留旧命令兼容）**：
   - `clean` 与 `cache` 共用同一套缓存根与路径解析、过期判定与受保护集合逻辑。旧 `--scope` 全部取值（`target/temp/stray/script/local/cache/download/all`）继续接受；`cache report`／`cache prune [--apply]` 保留。
   - 新增选项（全部可选，默认值向后兼容或更安全）：
     - `--cache-dir <路径>`：覆盖工具链缓存目录（优先级高于 `WHCODE_TOOLCACHE` 环境变量与默认 `local/toolcache`）。
     - `--policy-file <路径>`：外部规则文件（纯文本，每行 `keep <glob>`、`delete-local <glob>`、`temp-prefix <前缀>` 或 `#` 注释），允许不修改代码即可覆盖本地目录清理白名单与额外保留项，缺省用内置默认策略。
     - `--max-age-days <天数>`：收紧或放宽临时／陈旧产物的年龄门槛（默认沿用 30 分钟活跃保护窗口，对 `temp` 默认 30 分钟不变，工具链旧版本与陈旧 target 子项按显式选项判定，避免误删刚下载文件）。
     - `--ignore-active`：显式跳过编译进程占用检查（默认关闭，只在用户明知时开放）。
     - `--json`：`clean` 与 `cache report` 以 JSON 输出机器可读结果（工具自生成 JSON 转义，不新增解析依赖）。
   - **进程与自身占用处理（去自锁、不复制自身、不启动动态路径进程）**：遵守 ADR-109 §4 的安全约束（不复制自身 exe、不启动动态路径子进程）。进程保护只把正在执行编译的 `rustc.exe`／`rustdoc.exe`／`cargo-clippy.exe` 视为阻塞性构建进程（`--ignore-active` 可显式豁免）；父 `cargo.exe` 包装器不再触发假拒绝。对 `target` 目录采用**子项级扫描**（`incremental`、`build`、过期缓存文件等）并显式识别 `std::env::current_exe()` 所在文件为受保护对象：占用中不可删对象计入 `protected_skipped`（与 `failures`、`blocked` 分开统计，退出码只在真实删除失败时非零），`bytes_freed` 只计已确认不存在的对象。
   - **真实缓存与工具链版本回收**：`cache` scope 清理过期增量编译缓存、`__pycache__`／`*.pyc`（历史遗留兜底，仍保留）与过期陈旧构建中间目录；新增 `toolchain` scope（同时并入 `all`）只回收**非当前锁定版本**的 llvm-mingw 解包目录与压缩归档（当前锁定版本由 `setup_windows_llvm::LLVM_MINGW_VERSION` 派生，当前正在解析使用的工具链目录永不删除）。`download` scope 清理 `local/` 旧归档模式并补 `build-release-*` 等已确认可再生产的发布产物目录模式；当前 DuckDB 版本的载荷与 `.cache` 归档受保护，不删当前版本。`vendor/` 非当前版本解包目录仅在显式 `--scope vendor-old` 下且默认 dry-run 时列出，默认 `all` 仍跳过 `vendor/` 以守最小惊讶原则。
   - 清理汇总分组由收集到的条目动态生成（不再用硬编码列表漏组），`--scope local` 保留旧映射但打印明确说明。所有错误前缀改为 `whcode-xtask clean`／`whcode-xtask cache`。

2. **测试临时目录 RAII（`test-support` 特性）**：
   - `whcode-platform` 增加 `test-support`（默认关闭、零新增外部 crate）特性与 `testing::TempDir`：`Drop` 自动 `remove_dir_all` 并对 Windows 句柄释放延迟做有界退避重试（永不 panic）；命名统一带 `whcode-` 前缀与进程 ID＋原子序号（保证 `clean` 可兜底）；根目录解析支持 `WHCODE_TEST_TMP_ROOT` 与 `new_in` 参数覆盖（不依赖不安全的 `env::set_var` 测试手段，环境解析拆纯函数单测）。
   - 替换全部 6 处泄漏夹具为持有守卫；生产构建默认不含 `testing` 模块。

3. **CI 缓存与去硬编码**：
   - 遵循 ADR-082“单键 >2 GB 撤回”与本次用户决定，**不缓存 `target/`**。
   - Cargo registry／git 缓存键格式统一为 `cargo-<lane>-<os>-<目标三元组>-<rust-toolchain 与 Cargo.lock 哈希>-<feature/lane 标识>`，并配同前缀 `restore-keys`；DuckDB 缓存键引用顶层 `env.DUCKDB_VERSION`（消除每条 key 里散落的 `2.0.1` 字面量），并由 `test_duckdb_version_single_source` 校验 workflow `env.DUCKDB_VERSION` 与 Rust 单一常量一致。
   - `build-release.yml` 接入 LLVM 工具链、DuckDB `.cache` 与 Cargo registry／git 缓存（手动触发 workflow_dispatch 时 `release` job 因无 tag 自动跳过）。
   - `supply-chain` 缓存已安装的 `cargo-deny`／`cargo-audit` 二进制目录（键精确绑定工具版本与 runner 平台，精确命中才跳过 `cargo install`，避免跨版本误命中）。
   - `build-info [--json]` 与 `fetch-duckdb` 进入 `whcode-xtask`（与 `whcode-dev` bin 共用 `lib.rs`），CI 与脚本可读取结构化版本信息。

4. **标准 Cargo 布局与去绕行**：
   - `src/bin/xtask.rs` 迁至 `src/bin/xtask/main.rs`，删除全部 `#[path = "xtask/..."]`；`Cargo.toml` 更新 bin path，`arch_check.rs` 的 `crate_roots` 同时识别 `src/bin/*.rs` 与 `src/bin/*/main.rs` 并补单测；`architecture.toml` 更新 `root` 与 `src/lib.rs` 分层。
   - 共享 `util` 移到 `whcode-dev/src/lib.rs` 导出（保持纯 Rust、零内部 crate 依赖、不链接 DuckDB），各 xtask 子模块改 `use whcode_dev::util;`，删除重复 `#[path]` 与 `clippy::duplicate_mod` 豁免。
   - `package_windows.rs` 版本解析测试改用合成临时夹具测解析规则，并用 `env!("CARGO_PKG_VERSION")` 动态核对工作区版本，不写死版本字面量。

5. **既往门禁放宽收口**：
   - TUI 库内联单元测试移入同目录 `src/tests.rs`（相对路径不变），`lib.rs` 回到全局 6000 行上限内，删除 `architecture.toml` 的 `max_file_lines = 6500` 覆盖。
   - `file_index` perf 测试改为同夹具多轮交错测量（预热＋串/并交替取中位数），消除并发负载相位干扰，阈值收紧回 `6 倍＋400 ms`（须以本机连续多轮实测余量验证，证据入审计报告与测试注释）。
   - 清理“未迁移的 Python 门禁仍在 `.github/scripts/**`”“clean.py”等失实自述。

6. **预发布交付**：
   - 工作区版本升至 `0.1.2`（最新正式版仍为 `0.1.1`），推送 `main` 且 CI 全绿后推送预发布标签 `v0.1.2-pre.1`（SemVer 2.0.0 预发布语法，`build-release` 的 `tag_version_matches` 支持 `v<version>-<后缀>` 前缀匹配，tag 含 `-` 自动加 `--prerelease`），按既有 CHANGELOG 预发布快照节先例记 `## [0.1.2-pre.1]`。

## 3. 正负和解

- **正面**：文档与工具行为一致；TEMP 与缓存垃圾从“无限制造＋工具空转”变为“源头 RAII 回收＋兜底可清”；CI 缓存键消除跨目标误命中且扫描器二进制不再每次源码编译；结构去绕行、版本去硬编码；发布链路拿到真实三平台预发布产物证据。
- **负面与承担者**：从 `cargo run` 内部执行 `target` 清理时，正在运行的 `whcode-xtask.exe` 文件自身无法删除，被保留并如实记为受保护跳过，因此该调用形式不等于 `cargo clean` 的彻底清空（承担者：开发者；和解理由：不复制可执行文件、不引入延迟删除脚本的安全边界优先）；TUI 测试拆出单独文件使模块测试定位多一步（承担者：维护者）；Cargo 缓存键增加维度会减少跨 feature 误复用，初期缓存键条目增多（承担者：CI 存储配额；由不缓存 `target/` 的大头策略对冲）。

## 4. 已知限制与失效条件

- **已知限制**：① `cargo run` 下运行中的 `whcode-xtask.exe` 本体不可自删，彻底清空 `target/` 仍应在外部 shell 执行 `cargo clean` 或用外部 `CARGO_TARGET_DIR` 运行工具；② 未匹配策略模式的 `local/` 未分类杂项目录不在默认清理范围内（防误删用户数据）；③ `lru 0.16.4` 的 informational(unsound) 提示与 `zvariant` 5 系的 unmaintained 提示上游仍无兼容替换版本，保持提示可见不压制；④ SA-013 的 Check 517／518／555 与 ZC-023 仍需产品功能补齐，到期日 2027-06-30；⑤ 本地工作树若含未提交的并行会话改动，本地测试结论不作提交树验收依据，验收以远端干净提交 CI 为准（ADR-037）。
- **失效条件**：工具链缓存结构（llvm-mingw 解压顶层目录名）变更、Windows 对运行中可执行文件删除语义变化、GitHub Actions 缓存配额或 `actions/cache` 行为变更、`test-support` 被错误启用进默认生产特性时，本 ADR 对应条款失效并须复审。

## 5. 复审触发（绑定命令＋判定规则）

1. `cargo test --locked -p whcode-dev --bin whcode-xtask clean` 或 `cache` 测试失败，或 `cargo test --locked -p whcode-platform --features test-support testing` 失败 ⇒ 立即复审清理与 RAII 语义并回退对应提交。
2. `whcode-xtask clean --scope temp --apply` 在确认无其他活跃构建时返回非零（非参数错误） ⇒ 复审进程保护或权限处理。
3. `whcode-xtask arch-check` 输出中再次引入 `whcode-tui` `max_file_lines` 覆盖或 `whcode-xtask` 行数上限超出 `6000` ⇒ 判本 ADR 结构条款失效，须新 ADR 说明。
4. 系统 TEMP 下 `whcode-*`／`wt-probe-*` 在常规全量测试后超过 200 个 ⇒ 复审是否出现新的无守卫测试夹具。
5. CI Cargo 缓存命中率持续低于 50% 或出现跨目标混用迹象 ⇒ 按 ADR-109 §5.4 复审缓存键维度。
