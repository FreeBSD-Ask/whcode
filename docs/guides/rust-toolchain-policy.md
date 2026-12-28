# Rust-only 工具链政策（Python 禁令）

- **日期**：2026-11-30（2026-12-26 复核） | **依据**：ADR-107、任务书 v3.1 TB-02／TB-03、任务书 v4 TB-11
- **强制级**：仓库内所有构建、测试、门禁、诊断、清理、打包、发布、审计工具
- **目标态**：仓库内没有被执行的 Python；CI 不安装 Python；本地与 CI 命令同源
- **当前状态（2026-12-26）**：`git ls-files '*.py'` 为 0；`whcode-xtask python-inventory` 为 0/0；
  `whcode-xtask toolchain-no-python` 的迁移缺口登记表已清空（0 个工作流登记，工作流中无 Python 执行）。
  §2 与 §4.1 保留为迁移过程与等价性证据，不再代表当前缺口。

## 1. 允许的执行者

| 类别 | 允许 | 职责 | 不允许 |
|---|---|---|---|
| Rust 工具面 | `whcode-dev`、`whcode-xtask`（已交付）及 workspace 内二进制 | 门禁、生成、校验、打包、清理、证据落盘 | 绕过 `whcode-app`／`whcode-store` 直接写业务表 |
| 数据面 | DuckDB CLI 2.0.1 | 建库、播种、查询校验、导入导出 | 应用 schema 语义、业务规则、权限 |
| CI 胶水 | Shell／PowerShell | 设置环境、调用上述工具、传递退出码 | 解析数据库结果、拼接 SQL、实现判定逻辑 |

## 2. 迁移清单（历史，2026-11-30 起）

迁移启动时 `python .github/scripts/*.py` 共 26 个根脚本＋8 个子目录脚本，按批次迁移：

| 批次 | 脚本（示例） | 目标子命令 | 验收 |
|---|---|---|---|
| B1 门禁 | 已迁移并删除（2026-12-05）：`traceability.py`、`check_counts.py`、`check-docs-style.py`、`check-eol.py`、`check-knowing-first.py`、`check-adr-limits.py`、`check-standards-baseline.py`、`doc_counts.py`、`i18n-po.py` | `whcode-xtask traceability/counts/docs-style/eol/knowing-first/adr-limits/standards-baseline/i18n-po` | 旧脚本与新子命令输出／退出码对照；CI 切换 |
| B2 治理 | 已迁移并删除（2026-12-05）：`coherence.py`、`check-coverage.py`、`check-eol.py`、`check-workflows.py`、`check-actions.py`、`check-code-scanning.py`、`check-release.py` | `whcode-xtask coherence/workflows/check-actions/code-scanning/check-release` | 反例、报告 JSON 与退出码等价 |
| B3 构建与发布 | 已迁移并删除：`i18n-po.py`、`clean.py`、`setup-windows-llvm.py`（2026-12-05）、`package-windows.py`（2026-12-07）、`make-brand-assets.py`、`subset-fonts.py`（2026-12-14，`--features assets`） | `whcode-xtask clean/package-windows/fonts/setup/brand-assets/subset-fonts` | 打包产物哈希与安装验证；清理清单；`setup-windows-llvm` 为路线 B（curl＋系统 tar，ADR-118）；品牌与字体产物与母版／字符集一致 |
| B4 测量与冒烟 | 已迁移并删除（2026-12-05／06／15／16／25）：`tui-smoke.py`、`web-smoke.py`、`analyze-nfr204.py`、`benchmarks/check-frontend-budget.py`、`benchmarks/measure-resources.py`、`benchmarks/run-baseline.py`、`benchmarks/measure-memory-pressure.py`、`smoke-sensenova.py`、`benchmarks/pr-bench-gate.py`、`benchmarks/measure-nfr-budgets.py`（nfr205/206 于 2026-12-16 迁 PTY 与测试自采样，ADR-130）、`web-ui-check.py`（2026-12-15，Rust CDP：`web-a11y-check`／`web-mobile-check`）、`gui-probe.py`（2026-12-25，Rust GUI 探针） | `whcode-xtask tui-smoke/web-smoke/analyze-nfr204/frontend-budget/measure-resources/run-baseline/measure-memory-pressure/smoke-sensenova/pr-bench-gate/measure-nfr-budgets/web-a11y-check/web-mobile-check` | 同夹具测量；无凭据自跳过；证据落盘 |
| B5 平台脚本 | 已迁移并删除：`platform-matrix/cross-check.py`、`platform-matrix/record_deps.py`（2026-12-05） | `whcode-xtask cross-check/record-deps` 或 CI 胶水 | FreeBSD／NetBSD 证据通道保持 |

迁移顺序按依赖：B1 先做，因为后续批次要用门禁验证；数据库工具链的 Python 已在 v3.1
完成，不在本表。

## 3. 等价性要求

1. 每个脚本迁移前记录：输入、输出格式、退出码、失败路径、CI 调用点。
2. 新 Rust 子命令必须通过“旧输出／新输出”对照测试；允许更稳定的 JSON，但判定语义不得弱化。
3. 失败路径必须有非 0 退出码测试；不得“失败仍 exit 0”。
4. 迁移期旧脚本只作对照，不再修改判定；切换 CI 后删除。
5. 删除 `requirements-dev.txt`、CI 的 `setup-python`／`pip install`／Python 缓存键；
   同步更新 `AGENTS.md`、`CONTRIBUTING.md`、`quickstart.md` 的命令示例。

## 4. 防复活门禁

已实现 `whcode-xtask toolchain-no-python`（2026-12-03，T457）：

- 扫描 `.github/workflows/**`：命令位置的 `python`／`python3`／`py`／`pip`／`pip3` 执行路径
  即失败；工作流安装 Python（`pkg install -y python3`、`pkgin -y install python3`、
  `apt-get install` 等，由 `installs_python` 判定）同样失败（Check 529“CI 不安装 Python”）。
  注释、`echo` 与 `cargo` 等非安装命令不误报；
- 迁移期登记表已清空（2026-12-26）：`platform-verification.yml` 的例外随 `gui-probe.py` 迁出而收缩，
  `REGISTERED` 为空；新增例外须在工具内写明原因与退出条件，登记收缩需随迁移批次同步；新增未登记执行即失败；
- 植入样本验证失败路径（`run: python3 foo.py` 必须被抓到，注释与 `cargo` 命令必须
  放过），避免“当前为空”的假绿；
- 门禁本身用 Rust 实现，不依赖 Python；CI 的 `docs-gates` 已调用该门禁。

### 4.0.1 BSD 证据通道例外（已移除，2026-12-28）

- **历史（SA-010，2026-12-27）**：`.github/workflows/platform-verification.yml`、
  `platform-verification-scheduled.yml`、`build-release.yml`、`a2-diagnosis.yml` 的 BSD job
  曾通过 `pkg install -y python3` 安装系统 Python，供 DuckDB 源码构建与
  `.github/scripts/platform-matrix/bsd-duckdb.sh` 的版本探测使用。
- **移除（2026-12-28）**：DuckDB 2.0.1 的 CMake 把 Python3 当作可选依赖（`find_package(Python3)`
  非 REQUIRED，缺 Python 时跳过扩展仓库步骤；构建依赖 PR #11713 已消除），BSD 通道不再安装
  Python；`bsd-duckdb.sh` 与 `package-freebsd.sh` 的版本记录改为“不适用”，不再探测 `python3`。
  仓库内无 Python 脚本被执行（`python-inventory` 跟踪 0 个，`toolchain-no-python` 登记表为空）。
- **复审触发**：BSD 上 DuckDB 源码构建重新需要 Python，或 `toolchain-no-python` 把
  `.github/scripts/**` 纳入扫描时。

## 4.1 迁移进度（2026-11-30）

首批已迁入 `whcode-xtask`（`whcode-dev` 包的第二二进制，不新增 crate）：

| 子命令 | 对应旧脚本 | 等价证据 |
|---|---|---|
| `eol` | `check-eol.py` | 同输入均为“跟踪 1036、跳过二进制 132、CRLF 0、BOM 0”，退出码 0 |
| `docs-style` | `check-docs-style.py` | 同输入均为“文档文风：无违规”，退出码 0 |
| `counts` | `check_counts.py` | 同输入均为 FR=206／tasks=457／checks=529、证据态分布一致、退出码 0 |
| `i18n-po` | `i18n-po.py` | `--check` 均报“PO 源文件已与内建目录同步”，退出码 0 |
| `check-actions` | `check-actions.py` | 离线模式均报“离线 SHA 比对；清单复核日期 2026-11-28”，退出码 0；`--online` 联网复核真实仓库通过（清单内全部 action 均为上游最新）；`--update` 在同一 workflow 夹具上写出的清单与 Python 版逐字节一致 |
| `adr-limits` | `check-adr-limits.py` | 同输入均为“新 ADR 46 份合规，存量豁免 63 份”，退出码 0 |
| `knowing-first` | `check-knowing-first.py` | 同输入均为“18 个落点、17 个未勾选任务带认知卡标注”，退出码 0 |
| `standards-baseline` | `check-standards-baseline.py` | 默认与 `--strict` 均通过，退出码 0 |
| `traceability` | `traceability.py` | 均零断链；`--selftest` 四项通过，退出码 0 |
| `workflows` | `check-workflows.py` | 同输入均为“工作流语义门禁通过”，退出码 0 |
| `python-inventory` | 新增 | 21 个已跟踪脚本与台账 21/21 一致；新增未登记脚本即失败 |
| `coherence` | `coherence.py` | 五模式（pre／mid --independent／end --strict／--selftest／--ledger-check）stdout 逐行一致（行尾 CRLF/LF 为平台差异）、退出码相同；报告 JSON 去除 `generated_at` 后 53 条结果零差异（2026-12-05） |
| `cross-check` | `platform-matrix/cross-check.py` | BSD 目标未安装时两版均写 skipped 条目、退出码 0；JSON 去除 `generated_at_utc` 后结构与字段一致（2026-12-05） |
| `clean` | `clean.py` | 各 scope dry-run 对象数／释放量与 Python 逐值一致（all 1761 个／18.95 GiB 等）；结构、字段、`--record` JSON 一致；时间戳改用 UTC（披露差异）（2026-12-05） |
| `record-deps` | `platform-matrix/record_deps.py` | 七段 INI 字段名与顺序、`NO_EVIDENCE` 形态逐项一致；本机实跑输出与 Python 同形（动态值除外）（2026-12-05） |
| `setup-windows-llvm` | `setup-windows-llvm.py` | 路线 B（curl＋系统 tar，ADR-118）：`--selftest` 通过；`--print-env` 与 Python 版 LF 归一后逐字节一致；常量与 SHA256/字节双因子逐字搬移（2026-12-05） |
| `check-release` | `check-release.py` | 25 组对照用例（`--write`／`--tag`／`--arch` 筛选与非法值／0 字节与损坏归档／`.sha256` 字段与文件名不符／安装验证记录名·字节·摘要不符／`--record` 越界）stdout 与退出码逐字一致；夹具为真实 zip＋tar.gz |
| `tui-smoke` | `tui-smoke.py` | 同输入（真实 `whcode.exe`）三项检查全 PASS、退出码 0；报告 JSON 结构逐字段一致（仅换行为 LF 而非 Python 在 Windows 上的 CRLF）；缺可执行文件／路径越界的提示文案与退出码一致（越界按 xtask 约定为 2） |
| `web-smoke` | `web-smoke.py` | 真实 `whcode serve --web` 上两版均五项 PASS、退出码 0，stdout 逐字一致、报告 JSON 逐字段一致（仅换行按仓库 LF 口径）；rustls 0.23.46 客户端信任 workspace 自签证书（ADR-116；`--features web-smoke` 可选特性，默认特性不编译 rustls，避免把 ring 带进每条 `cargo run -p whcode-dev`），hostname 与链校验开启 |
| `analyze-nfr204` | `analyze-nfr204.py` | 同一 `timeseries.jsonl` 上两版 verdict 文件逐字节一致、`::notice` 摘要与 JSON 逐字一致（仅换行为 LF 而非 Windows 上的 CRLF）、退出码 0；复刻 CPython MT19937（`init_by_array`＋`randrange`）使 bootstrap 区间逐位对齐；`long-run.yml` 三步全部改走 xtask 后该工作流已移出迁移缺口登记 |
| `clean` | `clean.py` | 同输入（`--scope stray`／`--scope all` 的 dry-run）两版 stdout 逐行一致（仅 Windows 上 Python 输出 CRLF）、退出码 0；`--record` 证据 JSON 去除运行期 `date` 字段后逐字节一致；复刻 Python `fnmatch`、Windows junction／reparse 判定（`FileTypeExt`＋`MetadataExt`）、活跃窗口与构建进程保护；`build-release.yml`／`platform-verification.yml` 的清理步骤与 AGENTS.md §7.2 命令改走 Rust |
| `record-deps` | `platform-matrix/record_deps.py` | 同一 CI 作业环境（含 `DUCKDB_LIB_DIR`）下两版 `deps-windows.txt` 去除 `generated_at_utc` 时间戳后逐字节一致、退出码 0；`find_duckdb` 的载荷偏好键用宿主架构 MSVC 三元组（`host_triple()`）而非 rustc 的 gnullvm 编译目标，`merge_block` 保留 `cargo tree` 内部空行与 Python 同口径；`build-release.yml`／`platform-verification.yml` 的依赖记录步骤改走 Rust，`record_deps.py` 删除后该工作流移出迁移缺口登记 |
| `coverage`（CI 收口） | `check-coverage.py` | Rust 版 2026-12-01 已迁（crate 级行覆盖、阈值 90.0%、同两 crate），本批补 CI 收口：`platform-verification.yml` 覆盖率步骤解释器由 Python 换成 `cargo run … whcode-xtask coverage`、移出 `PYTHON_ALLOWLIST`、删除脚本；判定口径不变（实跑 app 90.15%／store 89.30%，`coverage-pilot` 仍为非阻断 schedule job）；`python-inventory` 台账 20/20 一致、`toolchain-no-python` 无未登记执行 |
| `eol`（收口） | `check-eol.py` | Rust 版 `whcode-xtask -- eol` 早已迁（跟踪文件、跳过二进制、CRLF／BOM 违规计数），CI 步骤（`platform-verification.yml` 多处）亦已走 Rust，Python 脚本已无 CI 调用；本批移出 `PYTHON_ALLOWLIST`、删除脚本、改 CONTRIBUTING.md 命令；实跑 CRLF 0／BOM 0、`python-inventory` 台账 19/19 一致、`toolchain-no-python` 无未登记执行 |

`whcode-xtask` 有 100 个单元测试（二进制判定、BOM／CRLF 归一化、四类文风规则、围栏与行内
代码跳过、Rust 仅注释、台账增删、计数与连续性和组织行映射、properties/PO 生成、JSON 解析
与 action SHA 比对、ADR 编号与承载节、任务块认知卡标注、标准基线六字段与 strict 注记、
FR 区间/并列与缺口解析、工作流 matrix/permissions、Code Scanning 仓库 URL 与告警摘要、
发布包名解析与 tag 版本比对、zip EOCD 与 tar 头校验、安装验证记录首部行与路径边界、
CPython MT19937 抽样序列与 OLS/无持续增长/清理周期判定、`clean` 的 fnmatch 与 evidence JSON
渲染、`record-deps` 的快照渲染与时间戳）。**2026-12-02（G5）**：`code-scanning`
子命令迁入（`gh api` 只作凭据与 HTTP 适配；真实仓库复核 0 条 open 告警），CI 的
`code-scanning` job 已改为 `cargo run … code-scanning`。**2026-12-03（G5）**：
`toolchain-no-python` 防复活门禁落地（4 个工作流登记为迁移缺口，植入样本测试通过），
CI 的 `docs-gates` job 除 `coherence` 外全部改走 `whcode-xtask`；`platform-windows` lane
的 eol／docs-style／knowing-first／adr-limits／standards-baseline／counts／traceability／
workflows／check-actions 共 9 步也已切换（setup-windows-llvm、smoke-sensenova、
coherence 仍为 Python；web-ui-check 已于 2026-12-15 迁为 Rust CDP）。`frontend-budget` 子命令迁入
（`whcode-xtask frontend-budget [--selftest]`，58 个 xtask 单测），`platform-windows`
lane 的前端预算步骤改用 Rust；gzip 由 `flate2` 计算，同输入比 Python `gzip.compress`
小约 1—2%（本批 app 11566 vs 11795 B、chat 7979 vs 8175 B、CSS 6004 vs 6123 B），
预算判定与退出码一致，量值差异在证据中登记。**2026-12-04（G5）**：`check-release`
子命令迁入（发布包 tag／版本／SHA256／安装验证记录四方一致校验），`build-release.yml`
的 1 处 `--write` 与 3 处 `--tag --arch` 步骤改走 `cargo run … check-release`，
发布 job 补装锁定工具链；迁移中发现并修复两处真实缺陷（1 MiB 栈缓冲在 Windows
主线程溢出栈、成功文案误用完整路径而 Python 只用记录文件名）。同批迁移 `check-actions --online`／
`--update`：`action-audit` job 改走 `cargo run … check-actions --online`（`gh api` 作凭据与
HTTP 适配，`releases/latest` 非语义化 tag 或 404 时退回 tags 取最高语义版本）；真实仓库
联网复核通过（清单内全部 action 已为上游最新），`--update` 写出的 `action-versions.json`
与 Python 版逐字节一致，复核日期随之刷新为 2026-12-03（UTC）。同批迁移 `tui-smoke`：
`build-release.yml` 的 Windows amd64／arm64 与 FreeBSD 的 TUI 冒烟步骤改走
`cargo run … tui-smoke`，报告 JSON 结构与 Python 版逐字段一致，四项人工缺口继续显式
登记（V-003）。同批迁移 `web-smoke`（ADR-116：`whcode-dev` 引入 rustls 客户端，信任锚
为 workspace 自签证书、hostname 与链校验开启；`Connection: close` 定界下服务端不发
TLS close_notify，按连接关闭定界并在头声明 Content-Length 时校验 body 读满）；
`build-release.yml` Windows 两档与 FreeBSD 的 Web 冒烟步骤改走 Rust，两版报告逐字段
一致。`analyze-nfr204.py` 同批迁移（`whcode-xtask analyze-nfr204`，复刻 CPython MT19937
使 bootstrap 区间逐位对齐；`long-run.yml` 三步全改 Rust 后该工作流移出缺口登记）。
**2026-12-05（G5）**：`check-actions`／`check-code-scanning`／`check-release`／
`check-workflows`（B2）以及 `tui-smoke`／`web-smoke`／`analyze-nfr204`（B4）七个脚本的
Rust 版早已落地并通过等价性对照，本批补收口：`platform-verification.yml`（measurements／
perf-budget／desktop 三处语义门禁与 measurements 的 action 门禁）、`codeql.yml`（仅 rust
job，工具链就绪后执行）、`package-freebsd.sh`（TUI／Web 冒烟）的全部解释器换成
`cargo run … whcode-xtask`；七脚本移出 `PYTHON_ALLOWLIST` 并删除；`codeql.yml` 移出
`toolchain-no-python` 迁移缺口登记（登记由 3 个降至 2 个）。同时 `axioms.toml` 的
`delegate` 改为 `delegate:rust:<子命令>`，`coherence pre` 由 9 条“门禁脚本不存在”反例
回到 0（ADR-085 修订，2026-12-05）。同批 `benchmarks/check-frontend-budget.py` 删除（Rust 版
已在 CI 使用）；`benchmarks/measure-resources.py` 迁为 `whcode-xtask measure-resources`
（ADR-121，`sysinfo` 可选特性 `bench-measure`）：同夹具 `session_switch` 两版均 PASS，
报告键集与判定一致，峰值 RSS 94.9／99.4 MB、CPU 47.27／47.83 s、样本 985／936，数值差异
按 ADR-121 登记为统计口径差异（预算判定不受影响）；`platform-verification.yml` 测量步骤改走
Rust，脚本删除（`PYTHON_ALLOWLIST` 11→10）。
**2026-12-05（G5）**：`clean.py`（B3）迁为 `whcode-xtask clean`，`platform-matrix/record_deps.py`
（B5）迁为 `whcode-xtask record-deps`，`check-coverage.py`（B2）迁为 `whcode-xtask coverage`；三脚本
删除，`build-release.yml`／`platform-verification.yml` 的清理、依赖记录与覆盖率步骤改走 Rust，
`clean.py`／`record_deps.py` 的两个工作流随之移出迁移缺口登记。`check-coverage` 迁于 2026-12-01
（`whcode-xtask coverage`，crate 级行覆盖、阈值 90.0%），本批补 CI 收口：步骤解释器由 Python 换成
Rust 等价版、移出 `PYTHON_ALLOWLIST`、删除脚本。迁移中修复 `record-deps` 两处真实缺陷：
`find_duckdb` 的载荷偏好键误用 rustc 的 gnullvm 编译目标（不匹配任何 vendor 载荷目录名，
应改用宿主架构 MSVC 三元组）与 `merge_block` 逐行过滤丢弃了 `cargo tree` 内部空行（应保留
块内空行、仅剥离首尾）。**当时跟踪 6 个 Python 脚本**（2026-12-06 再删 `pr-bench-gate.py` 后）：
`check-actions`、`check-code-scanning`、`check-release`、`check-workflows`、`tui-smoke`、
`web-smoke`、`analyze-nfr204` 的 Rust 版早已落地并通过等价性对照，本批补齐收口——CI 与
`package-freebsd.sh` 的解释器由 Python 换成 `cargo run … whcode-xtask`，移出
`PYTHON_ALLOWLIST`、删除脚本；`codeql.yml` 随之移出 `toolchain-no-python` 迁移缺口登记。
`check-frontend-budget.py`（B4）的 Rust 版 `whcode-xtask frontend-budget` 早已在 CI 使用，
同批删除残留脚本与文档命令。`measure-resources.py`（B4）迁为
`whcode-xtask measure-resources`（ADR-121：`sysinfo` 可选特性 `bench-measure`，同夹具
session_switch 两版均 PASS。峰值 RSS 94.9／99.4 MB、CPU 47.27／47.83 s，口径差异已登记）。
`smoke-sensenova.py`（B4）迁为 `whcode-xtask smoke-sensenova`（curl 路线 B、密钥只进临时
`-K` 配置不进 argv；同凭据实跑两版均 PASS，记录仅时序差）。`requirements-dev.txt` 因此
只剩 `gui-probe.py`（Pillow）与 `measure-nfr-budgets.py` 的 pywin32 控制台测量需要（两者
后续均已迁出，见下文）。`run-baseline.py`（B4）迁为 `whcode-xtask run-baseline`
（ADR-121 的 `bench-measure` 特性：`sysinfo` 取 CPU／内存、PowerShell CIM 取 OS、
`rustc -vV` 取工具链；静态检查与 123/123 单测通过；以 `--bench-exe` 对既有 release
产物完成 live 对跑——顶层与纪律字段键集完全一致、`runs`／`db_bytes` 相同，吞吐差异属
单机单次波动；默认 `cargo run --release` 路径仍受本机安全软件与本机在途编译错误阻塞，
如实登记（`--bench-exe` 仅诊断用，CI 不带））。`measure-memory-pressure.py`（B4）迁为
`whcode-xtask measure-memory-pressure`：并发读者与写入压力两场景，std `TcpStream` 回环
HTTP＋`sysinfo` 50 ms 采样；默认规模同机对照——场景键集完全相同、RSS 中位 46.11／46.31 MB
（读者）与 48.89／49.50 MB（写入），只记录不判定不变。`benchmarks/pr-bench-gate.py`
（B4）迁为 `whcode-xtask pr-bench-gate`：runner 类别逐字复刻 CPython
`platform.platform()` 的 Windows 分支（CIM `Version`／`ProductType`／
`ServicePackMajorVersion`，客户端／服务器发行名同表），本机 Python 3.15.2 实测
`Windows-11-10.0.26300-SP0` 与 Rust 输出逐字一致；`--self-test` 六探针等价；
`platform-verification.yml` 的 PR 门禁步与 perf-budget 基线步改走 Rust，脚本删除
（7→6）。`benchmarks/measure-nfr-budgets.py`（B4）逐键迁为 `whcode-xtask measure-nfr-budgets`：nfr201/202
（serve 空载与 10 万事件活跃 RSS）先迁，同夹具两版判定一致（NFR-201 均临界 FAIL 35.07／36.18 MB、
NFR-202 均 PASS 40.62／41.99 MB）；nfr205/206（控制台驱动）当时按 §5 登记局部缺口、脚本保留、
desktop job 仍调 Python，后于 2026-12-16 分别迁为 PTY 与测试自采样（ADR-130），脚本随之删除。2026-12-07
再迁移并删除 `package-windows.py`（`whcode-xtask package-windows`：白名单打包、确定性 zip、
仓库外安装验证与记录；与旧脚本同夹具对照：包内白名单一致、同 `SOURCE_DATE_EPOCH`
两次打包字节一致、安装验证三条命令通过、`check-release --write` 四方一致）。
`benchmarks/` 目录至此无 Python 脚本。
（`web-ui-check.py` 已于 2026-12-15 迁为 Rust CDP；`gui-probe.py` 于 2026-12-25 随 GUI 探针改走
Rust 而删除（commit `e82b2381`），同批删除 `requirements-dev.txt`；2026-12-26 复跑
`whcode-xtask python-inventory` 为“跟踪 0 个、台账 0 个”。）
2026-12-14 迁移并删除 `make-brand-assets.py`（`whcode-xtask brand-assets [--check]`，
`--features assets`：image／ico／roxmltree，母版 SVG 解析与 ICO 编码纯 Rust，产物入库、
`--check` 漂移门禁）与 `subset-fonts.py`（`whcode-xtask subset-fonts [--out] [--check]`，
`--features assets`：allsorts 原生支持 CFF 故 OTF 保格式且体积更小，ttf-parser 只做字符→
字形映射；新增自校验断言字符集全部保留）。字体子集化不再依赖 fonttools。

其中 `web-ui-check.py`（Playwright＋Chromium 驱动键盘／RTL／ARIA）已于 2026-12-15 迁为
Rust CDP 并删除：`whcode-xtask web-a11y-check`（键盘循环／RTL／焦点／ARIA，证据
`artifacts/web-ui-ci/summary.json`）与 `whcode-xtask web-mobile-check`（三视口布局与
44px 命中区，决策 10）；两者共用 `web-cdp-common`（serve 生命周期＋按键注入），
chromiumoxide 只挂 `web-cdp` 特性，CI 的 tablist 步骤不再 `pip install playwright`。
`gui-probe.py`（OS 级按键注入与窗口探针）与 `measure-nfr-budgets.py` 的 nfr205/206（pywin32
控制台驱动）曾按 §5“无法在合理成本内等价迁移”条款登记为缺口：Windows 控制台输入注入无经审计的
纯 Rust 等价物（`enigo`／`xcap` 只能覆盖按键与截像素统计，AttachConsole 语义需 Win32 调用，
违反本仓零 unsafe 铁律）。该缺口已按当时写明的退出条件收口：nfr205/206 于 2026-12-16 改由 PTY
与测试自采样路线重定义（ADR-130，含威胁模型复审），`gui-probe.py` 于 2026-12-25 由 Rust GUI
探针取代（commit `e82b2381`），`toolchain-no-python` 的 workflow 登记随之收缩。

## 5. 已知限制与失效条件

- 迁移已完成（2026-12-26）：Python 不再是实际执行者；“零 Python”已由 `python-inventory` 与
  `toolchain-no-python` 门禁承载；历史上的等价性证据仍按 §4.1 保留。
- GitHub 官方 action、CodeQL CLI、SonarCloud 扫描器等外部工具不在自研工具链范围；
  它们由 workflow 调用，不算仓库内 Python 代码。
- Rust 重写可能改变输出格式；下游解析方必须同步，不能只改工具不改消费方。
- 某脚本若无法在合理成本内等价迁移，登记缺口、责任人与退出条件；不得保留隐式 Python 路径。

## 6. 复审触发

1. `rg -n 'python|python3|pip install' .github crates docs/guides specs/001-whcode-harness` 出现新的执行路径。
2. `toolchain_no_python` 契约失败。
3. `whcode-xtask` 子命令与旧脚本判定不一致。
4. 新增工具或 CI 步骤使用非 Rust 执行者。
