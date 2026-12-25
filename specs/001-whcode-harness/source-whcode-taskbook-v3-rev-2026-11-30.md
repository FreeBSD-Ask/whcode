# WHCode 技术任务书 v3.1 修订（2026-11-30）

**状态**：已登记；TB-01—TB-03 本地实施完成，CI 未回填（用户指令，2026-11-30）

**基线**：`source-whcode-taskbook-v3.md`（《WHCode 技术任务书 v3.0》，2026-10-20，只读，不改写）

**性质**：增量修订。本文件只替代下列 TB 条目直接涉及的 v3 条款；v3 其余条款、
FR／NFR／V 编号与里程碑划分继续有效。两者冲突时，就 TB 条目覆盖的范围以本文件为准；
未覆盖范围仍以 v3 与 `spec.md` 为准。

**依据**：用户 2026-11-30 指令（五项修订＋全局编程要求）；ADR-034（DuckDB 2.0 适配）；
ADR-042（连接线程预算）；ADR-103（Code Scanning advanced setup）；NFR-215（内存安全）；
`docs/guides/axiom-system.md` 与 `specs/001-whcode-harness/coherence/axioms.toml`。

## 0. 修订摘要

| 条目 | 主题 | 当前事实 | 修订目标 |
|---|---|---|---|
| TB-01 | DuckDB 引擎与 CLI 版本 | 引擎、CLI、crate 已锁 2.0.1／`=1.20001.0`（2026-11-30 实施） | 保持版本一致并防止 2.0.0 回流 |
| TB-02 | 数据库工具链形态 | 已迁移到 DuckDB CLI＋Rust（`whcode-dev`、`seed_fixture`） | 删除 Python 下载与夹具实现 |
| TB-03 | 数据库工具链语言边界 | Python DuckDB 依赖已清零；零 Python 契约通过 | 以 Rust 契约阻止复活 |
| TB-04 | CodeQL 语言覆盖 | 已覆盖 rust、javascript、actions | 把“Rust 必选”写成基线要求并持续取证 |
| TB-05 | Rust 内存安全 | workspace `unsafe_code = "forbid"`，活代码零 unsafe | 升为全局编程要求；任何自有 Rust 代码禁止 unsafe |

> 说明：TB-04 与 TB-05 的当前实现已存在，本次修订的作用是把它们从“实现事实”提升为
> **任务书基线条款**，防止后续批次回退；不是宣称新增了实现。TB-01—TB-03 尚未实施。

## 1. 事实基线（0 信任核验，2026-11-30）

| 事实 | 取值 | 证据来源 | 核验状态 |
|---|---|---|---|
| DuckDB v2.0.1 发布 | 2026-11-20T13:34:16Z，2.0.0 的 bug fix release | <https://github.com/duckdb/duckdb/releases/tag/v2.0.1> | 已核验 |
| `duckdb` crate `1.20001.0` | 2026-11-20T20:34:45Z 发布，MSRV 1.88，未 yanked | <https://crates.io/api/v1/crates/duckdb/1.20001.0> | 已核验 |
| 官方 Windows 预编译资产名 | `duckdb-shared-libs-windows-amd64.tar.gz`、`duckdb-shared-libs-windows-arm64.tar.gz` | v2.0.1 release 资产清单 | 已核验 |
| 官方 CLI 资产名 | `duckdb-cli-windows-amd64.tar.gz`／`.zip`、`duckdb-cli-windows-arm64.tar.gz`／`.zip` | v2.0.1 release 资产清单 | 已核验 |
| 仓库当前引擎 | 2.0.1（2026-11-30 实施） | `crates/whcode-dev`、CI `vendor/duckdb/2.0.1`、`bsd-duckdb.sh` | 已核验 |
| 仓库当前 crate | `=1.20001.0` | 7 个 `Cargo.toml`（6 个 crate＋tests） | 已核验 |
| CodeQL 当前语言 | rust、javascript、actions；`build-mode: none`；`security-extended` | `.github/workflows/codeql.yml`、ADR-103 | 已核验 |
| 当前 unsafe 代码 | 活代码 0 处；9 处命中均为注释 | `rg` 扫描＋`cargo test -p whcode-tests --test layering` 6/6 通过 | 已核验 |

**已取得的实施证据**：2.0.1 各归档的 SHA256 与字节数、2.0.1 FTS amd64／arm64 哈希、
2.0.0 数据库文件在 2.0.1 下的打开／写入／迁移结果、Windows amd64 构建与 store 201/201、
CLI 版本探测。**未取得的证据**：FreeBSD 2.0.1 源码构建与 CLI 运行结果、NetBSD 2.0.1
构建、ARM64 原生运行证据、完整 FTS 建索引与排序查询、2.0.0→2.0.1 回退演练。以上在取得
前仍标 `[待验证]`，不得写成已交付。

## 2. TB-01：DuckDB 引擎与 CLI 锁定 2.0.1

### 2.1 规范性要求

1. **引擎**：默认持久化后端的 DuckDB 引擎版本为 `2.0.1`。`duckdb` crate 精确锁定
   `=1.20001.0`，不得使用范围版本。
2. **CLI**：项目使用的 DuckDB CLI 与引擎同版本 `2.0.1`。CLI 不是可选装饰：它是
   TB-02 数据面的执行器之一，其版本必须与引擎一致。
3. **单一事实源**：版本号只允许在下列位置出现，且必须一致：
   - `Cargo.toml`（workspace 依赖与 7 个使用方：6 个 crate＋`tests`）；
   - `crates/whcode-dev/src/main.rs` 的版本常量与载荷表；
   - `.github/scripts/platform-matrix/bsd-duckdb.sh` 的标签、提交与安装前缀；
   - CI 的 `vendor/duckdb/<版本>` 路径与缓存键；
   - `PROVENANCE.txt`、`doctor --json` 的 `duckdb_engine_version`、依赖记录与发布包。
   禁止在某个文件里“就近”保留 2.0.0；历史 ADR、CHANGELOG、`artifacts/` 的存档记录
   不改写，但必须在同批文档中说明其历史身份。
4. **哈希与字节数**：Windows amd64／arm64 的 shared-libs 与 CLI 归档、FTS 扩展归档，
   必须由实施者下载后复算 SHA256 与字节数并写入常量；**不得沿用 2.0.0 的哈希**，
   不得以“官方未公布摘要”为由跳过校验。校验失败即中止，不以未校验文件继续构建。
5. **平台覆盖**：
   - Windows amd64／arm64：使用官方 2.0.1 预编译载荷；
   - FreeBSD：官方无预编译包，按 `bsd-duckdb.sh` 从标签 `v2.0.1` 源码构建，同时产出
     `libduckdb.so` 与 CLI（按 2.0.1 构建系统的实际开关开启 shell，实施时以 Makefile／
     CMake 选项为准，不凭 2.0.0 的变量名推断），CLI 供 TB-02 数据面使用；
   - NetBSD：平台证据通道按现有 ADR-082 节奏；源码构建脚本复用 FreeBSD 路径时同样锁
     `v2.0.1`，未取得证据时登记缺口；
   - 不新增 32 位目标，不因版本升级改变 ADR-013 的验收范围。
6. **兼容性**：必须实测 2.0.0 生成的数据库文件在 2.0.1 下打开、迁移、写入、重启；
   结果写入证据文件。未实测前，发布说明不得声称“无缝兼容”。
7. **回退**：保留 2.0.0 的 vendor 目录、哈希与 crate 锁定说明作为单提交回退路径；
   回退不得混用 2.0.0 引擎与 2.0.1 crate／CLI。

### 2.2 验收判据

- [ ] 活代码、CI、依赖清单中不存在 `2.0.0` 的版本引用（历史存档除外）；`rg` 结果可定位。
- [ ] `cargo tree -p whcode-store` 显示 `duckdb v1.20001.0`，`Cargo.lock` 同步。
- [ ] `whcode doctor --json` 的 `duckdb_engine_version` 为 `2.0.1`（或厂商前缀等价形式）。
- [ ] `fetch-duckdb`（或替代 Rust 工具）对 Windows 两架构校验通过，`PROVENANCE.txt`
      记录 2.0.1 与复算哈希。
- [ ] Windows amd64 构建、store 冒烟、FTS 检索通过；ARM64 打包通过；FreeBSD 源码构建
      与 store 冒烟取得结论（硬门禁，Windows 仍为唯一验收目标）。
- [ ] 2.0.0 数据库文件的打开／迁移／回滚证据已落盘。
- [ ] 发布包内 `duckdb.dll`／`libduckdb.so` 与 CLI 版本一致，安装验证记录含版本。

### 2.3 正负和解

- **正面**：2.0.1 修复 2.0.0 发布后发现的多类缺陷（profiler 输出、超大 chunk 转换、
  `ARRAY(SELECT ...)` 的 `ANY`／`ALL` 比较、Parquet NULL 统计、`TIMESTAMPTZ_NS` 转换等），
  补丁版本 API 风险低；CLI 与引擎同版本后，数据面与应用行为一致。
- **负面**：所有预编译哈希、FTS 扩展、CI 缓存、FreeBSD 源码构建与基准都要重跑；
  短期构建时间与证据成本上升。承担者是构建与发布通道，不是终端用户。
- **和解理由**：继续停留在 2.0.0 会把已修复缺陷带入默认持久化层；升级成本是一次性的，
  且可用单提交回退。补丁版本不改变存储主版本，回退路径明确。

### 2.4 三重时间

- **过去来源**：ADR-034／ADR-035 的 DuckDB 2.0 适配、ADR-042 的 CLI 2.0.0 线程测量、
  v3 的平台矩阵与测量纪律。
- **现在证据**：v2.0.1 release、crate 1.20001.0 元数据、仓库 2.0.0 引用点扫描。
- **将来失效条件**：DuckDB 2.0.x 停止维护、crate 1.20001.x 被 yanked、2.0.1 在任一硬
  目标平台构建失败、上游资产命名变化。

### 2.5 复审触发（绑定命令）

1. `cargo run -p whcode-dev -- fetch-duckdb --check` 失败 ⇒ 复审版本与哈希。
2. `cargo tree -p whcode-store | rg 'duckdb v'` 与 `doctor --json` 版本不一致 ⇒ 复审单一事实源。
3. DuckDB 发布 2.0.2 或 2.1 ⇒ 复审本条目，不自动跟随。

## 3. TB-02：数据库工具链融合 DuckDB CLI 与 Rust

### 3.1 定义与职责边界

“数据库工具链”指为构建、测试、基准、诊断、迁移、清理与发布而读写 DuckDB 文件或
管理 DuckDB 载荷的全部工具。其形态只允许两类：

| 面 | 执行者 | 职责 | 不承担 |
|---|---|---|---|
| 数据面 | DuckDB CLI 2.0.1 | 建库、播种夹具、查询校验、导入导出、迁移前后对照、性能夹具生成 | 应用 schema 语义、业务规则、权限 |
| 工具面 | Rust（workspace 内二进制／子命令／测试辅助） | 下载与校验载荷、安全解包、版本探测、应用级迁移、doctor、基准驱动、证据落盘 | 绕过 `whcode-app`／`whcode-store` 直接写业务表 |

Shell 只允许作为 CI 的胶水（设置环境、调用上述两类工具），不得在 Shell 内拼接 SQL
或解析数据库结果作为判定依据。PowerShell 同此口径。

### 3.2 构建前置工具

DuckDB 载荷的下载与校验发生在链接 `libduckdb` 之前，因此**不得**把它放进
`whcode-store`／`whcode-bin` 等已链接 DuckDB 的产物。实施时新增一个不链接 DuckDB 的
Rust 工具（建议名 `xtask` 或 `whcode-dev`，最终名以 ADR 为准），职责：

1. 按固定版本、URL、SHA256、字节数取得 Windows shared-libs 与 CLI；传输由系统 `curl`
   承担（Windows 10+ 自带），避免在 ARM64 上编译 `ring` 的 C 依赖；
2. 拒绝绝对路径、`..`、盘符、反斜杠成员名与符号链接，安全解包；
3. 写入 `PROVENANCE.txt`（版本、URL、哈希、字节数、成员清单）；
4. 校验已解包目录，供 CI 与本地复用；
5. 输出机器可读 JSON 与稳定退出码。

新增 crate 必须先有 ADR（仓库纪律：新增成员需 ADR 与分层白名单），并同步
`tests/contract/test_layering.rs` 的成员清单。该工具不得依赖 `whcode-store`。

### 3.3 现有工具迁移映射

| 现有对象 | 现状 | 迁移后 | 备注 |
|---|---|---|---|
| `.github/scripts/fetch-duckdb.py` | Python 下载／校验／解包 | 已迁移到 `crates/whcode-dev`，Python 文件已删除 | 保留同等安全校验与 PROVENANCE |
| `.github/scripts/benchmarks/measure-nfr-budgets.py` 的 `import duckdb` | Python 模块播种 10 万事件 | 已改调 `whcode-store` 的 `seed_fixture` | 参数绑定；Python 不触库 |
| `.github/scripts/benchmarks/measure-memory-pressure.py` 的 `import duckdb` | Python 模块播种压力夹具 | 已改调 `seed_fixture` | 参数绑定；Python 不触库 |
| `.github/scripts/platform-matrix/bsd-duckdb.sh` | Shell 源码构建 `libduckdb.so` | 保留 Shell 胶水，增加 `BUILD_SHELL=ON` 产出 CLI | 版本锁 `v2.0.1`；不作为 Python 替代品 |
| `.github/scripts/platform-matrix/record_deps.py` | Python 读 `doctor --json` 记录依赖 | 可保留 | 它不读写 DuckDB 文件，不属数据库工具链；若后续触库则按 TB-03 处理 |
| `requirements-dev.txt` 的 `duckdb==2.0.0` | Python wheel 依赖 | 删除 | 同步删除 CI 的 `pip install duckdb==2.0.0` 两处 |
| `docs/guides/knowing-before-doing.md` 的 Python 查询示例 | 文档示例 | 改为 DuckDB CLI 示例 | 文档口径与工具链一致 |

### 3.4 SQL 参数绑定（安全硬约束）

1. 任何外部输入（用户、配置、环境变量、文件名、网络响应、测试夹具的可变部分）进入
   SQL 时，必须使用参数绑定：Rust 用 `prepare`＋参数，CLI 用 `.parameter` 或等价的
   预编译参数机制。
2. 禁止用字符串拼接、`format!`、`format()`、f-string、模板替换组装含外部输入的 SQL。
3. 静态 SQL（无外部输入的字面量）可以直接执行；判定标准是“SQL 文本是否随外部输入变化”。
4. 动态标识符（表名、列名）无法绑定时，必须使用白名单映射，不得把外部字符串直接插入。
5. 违反上述任一条的实现不得合入；测试须包含注入形态的失败路径。

### 3.5 退出码与证据

- 工具成功返回 0，校验失败返回非 0，且不得“失败仍 exit 0”；`bsd-duckdb.sh` 的
  “始终 0、结论写证据文件”是历史例外，仅适用于该脚本，不得扩散到新工具。
- 机器可读输出使用稳定 JSON 信封（含 `schema_version`），人类输出不得替代机器判据。
- 证据落在 `artifacts/`，记录工具版本、DuckDB 版本、命令、输入规模与结论。

### 3.6 验收判据

- [ ] 数据库工具链清单中的每一项均可在“CLI 2.0.1”或“Rust”二选一中归类，无第三类。
- [ ] 构建前置工具不链接 DuckDB，可在干净仓库先于 `libduckdb` 构建运行。
- [ ] 外部输入 SQL 全部参数绑定；契约测试或代码审查记录可定位。
- [ ] 工具失败路径有非 0 退出码测试；成功路径有 JSON 信封测试。
- [ ] CLI 的版本探测输出 2.0.1，并与 `doctor` 的引擎版本一致。

### 3.7 正负和解

- **正面**：工具链收敛到两种可审计执行者；CLI 与引擎同版本，避免 Python wheel 的 ABI、
  平台与版本漂移；Rust 工具可复用现有类型与错误信封。
- **负面**：新增一个构建前置 crate 与维护面；CLI 分发增加平台资产与哈希；Windows 下
  路径、引号与退出码差异需要测试。承担者是构建与测试基础设施维护者。
- **和解理由**：Python 数据库工具链的隐性成本（wheel 可用性、ABI、CI 安装、两套错误
  语义）高于新增一个不链接 DuckDB 的小工具。CLI 是官方产物，行为与引擎一致。

## 4. TB-03：数据库工具链完全淘汰 Python

### 4.1 边界

本条的“淘汰 Python”限定于**数据库工具链**：任何为读写 DuckDB、生成数据库夹具、
校验数据库内容、管理 DuckDB 载荷而执行的 Python 代码或 Python 包依赖。以下不在本条
范围内，继续保留：

- 非数据库门禁脚本（`traceability.py`、`check_counts.py`、`check-docs-style.py`、
  `coherence.py`、`clean.py` 等），前提是它们不读写 DuckDB 文件；
- GUI 探针、字体子集等与数据库无关的 Python 工具；
- 历史 ADR、CHANGELOG、`artifacts/`、`research/` 中的存档文本（不改写历史）。

边界判定以“该代码是否直接或间接通过 DuckDB 驱动／CLI 访问数据库”为准，不以文件名
是否含 `db` 为准。

### 4.2 禁止形态

1. `import duckdb`、`duckdb.connect(...)`、任何 Python DuckDB 驱动；
2. `pip install duckdb`、`requirements*.txt` 中的 `duckdb` 包；
3. Python 调用 DuckDB CLI 后解析结果作为业务判据（若只是 CI 胶水且不解析 SQL 结果，
   按 TB-02 的 Shell 胶水口径处理；不得新增此类路径）；
4. 为数据库工具新增的任何 Python 第三方依赖；
5. 以“临时脚本”为名把 Python 数据库工具放进 `local/` 后又被 CI 或文档引用。

### 4.3 门禁

实施时新增一个 Rust 契约测试（建议 `tests/contract/test_db_toolchain_no_python.rs`），
扫描活代码范围（`crates/`、`tests/`、`.github/workflows/`、`.github/scripts/`、
`requirements*.txt`、`docs/guides/`），命中下列模式即失败：

- `import duckdb`、`duckdb.connect`、`pip install duckdb`、`duckdb==`；
- `.py` 文件中出现 `duckdb` 驱动导入或 `duckdb.connect`；
- 新增的数据库工具条目不在“CLI／Rust”白名单内。

扫描器必须排除历史存档目录，并在失败消息中给出文件与行号。门禁自身用 Rust 实现，
不引入新的 Python 数据库依赖。

### 4.4 验收判据

- [ ] 活代码与 CI 中 `import duckdb`、`pip install duckdb`、`duckdb==` 零命中。
- [ ] `requirements-dev.txt` 不含 `duckdb`；CI 两处 `pip install duckdb==2.0.0` 删除。
- [ ] 两个 benchmark 脚本不再导入 Python DuckDB 模块，改由 CLI 或 Rust 生成夹具。
- [ ] 新增契约测试通过，且能对故意植入的 Python 数据库调用报红（失败路径测试）。
- [ ] `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- eol`、`check-docs-style.py`、`check_counts.py`、
      `traceability.py` 全绿（非数据库门禁不受影响）。

## 5. TB-04：CodeQL 必须覆盖 Rust

### 5.1 规范性要求

1. Code Scanning 的分析语言必须包含 `rust`；当前矩阵为 `rust`、`javascript`、
   `actions`，不得移除 `rust`。
2. 使用仓库自管工作流（advanced setup），`github/codeql-action` 的版本与 commit SHA
   受 AGENTS §5.1 约束，登记在 `.github/scripts/action-versions.json`。
3. Rust 使用 `build-mode: none`；查询集 `security-extended`；若上游要求改为 autobuild，
   先复审 ADR-103 再改工作流。
4. `security/code-scanning` 保持 0 条 open 告警；告警只能由代码修复＋重新分析消除，
   禁止 dismiss 或关闭告警代替修复。
5. 威胁模型为 advanced setup 默认的 `remote`（ADR-103）。这是分析范围收窄，**不得**
   表述为“本地源类别已修复”；本地路径、环境变量、文件读取的真实收口仍按代码修复推进。

### 5.2 现有证据

- `.github/workflows/codeql.yml` 已含 `language: rust`、`javascript`、`actions`；
- ADR-103 记录了切换原因、威胁模型收窄与首次运行证据；
- 最近一次 CodeQL 运行 `46250480145`（2026-11-29，head `04bf986`）为 success；
  `check-code-scanning.py` 于 2026-11-30 复核为 0 条 open 告警；
- `check-code-scanning.py` 以 GitHub API 为唯一事实源，查询被阻塞时写“阻塞”并停下。

### 5.3 验收判据

- [ ] `codeql.yml` 的矩阵包含 `rust`，`build-mode: none`，`queries: security-extended`。
- [ ] `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- check-actions` 与 `check-workflows.py` 通过。
- [ ] `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- code-scanning` 返回 GO（0 open）。
- [ ] 最近一次 CodeQL 运行的 rust job 为 success，运行号写入证据。
- [ ] 若移除或替换 rust 语言，必须先有用户批准与 ADR 修订。

### 5.4 失效条件

上游 `codeql-action` 改名、`build-mode` 输入被移除、Rust 提取行为变化导致工作流失败、
GitHub 更改 Code Scanning 默认威胁模型。任一发生即复审本条目与 ADR-103。

## 6. TB-05：全局 Rust 零 unsafe

### 6.1 规范性要求（全局编程要求）

1. 自有 Rust 代码一律禁止 `unsafe`：包括 `crates/**`、`tests/**`、`build.rs`、示例、
   基准与测试辅助代码；形态包括 `unsafe {}`、`unsafe fn`、`unsafe impl`、`unsafe trait`
   与 `#[allow(unsafe_code)]` 规避。
2. workspace 根 `Cargo.toml` 保持 `[workspace.lints.rust] unsafe_code = "forbid"`；
   全部成员（含 `tests` 包）必须继承 `[lints] workspace = true`。`forbid` 不可被
   `#[allow]` 覆盖，这是编译期硬门禁。
3. 唯一例外是 ADR-015 批准的汇编：必须独立 crate／模块、提供安全包装、跨平台回退与
   差分测试；不得在现有 crate 内开洞。当前无此类例外。
4. 第三方依赖内部的 `unsafe` 不作零承诺：以版本锁定、依赖记录与最小特性控制风险；
   不得把“第三方有 unsafe”作为自有代码开洞的理由。
5. 禁止 `mem::forget`、`Box::leak` 规避生命周期；队列、缓冲、缓存有界；句柄 RAII。
6. 该要求适用于本仓库全部后续批次，不因任务类型（文档、CI、脚本）而豁免 Rust 代码。

### 6.2 立即纠正结果（2026-11-30）

- 扫描范围：`crates/`、`tests/`、`.github/`、`script/` 下的 `.rs` 文件，排除
  `vendor/`、`target/`、`research/`、`local/`。
- 命中 9 处，全部为注释或文档字符串中的“unsafe”字样（说明“零 unsafe”“禁 unsafe”），
  无实际 `unsafe` 块、`unsafe fn`、`unsafe impl`、`unsafe trait`。
- `cargo test -p whcode-tests --test layering`：6/6 通过，其中
  `crates_forbid_unsafe_code_via_workspace_lints` 校验全部 17 个成员继承 workspace lints。
- 结论：**无需代码修改**；本次纠正动作是确认现状、把要求升为全局基线、保留门禁证据。
  不以“扫描为零”替代后续编译期门禁。

### 6.3 持续门禁

1. `cargo clippy --workspace --all-targets -- -D warnings` 必须绿；
2. `cargo test -p whcode-tests --test layering` 必须绿；
3. 新增 crate 或成员时，必须同步 `[lints] workspace = true` 与契约测试成员清单；
4. 代码审查发现 `unsafe` 即阻断，不以“性能需要”“平台需要”为由放行；平台能力缺口
   按 ADR-077 登记为限制或降级，不开 unsafe。

### 6.4 验收判据

- [ ] `Cargo.toml` 的 `unsafe_code = "forbid"` 存在且未被弱化。
- [ ] 17 个成员全部继承 workspace lints；契约测试通过。
- [ ] 活代码 `rg` 无实际 `unsafe` 形态；命中仅注释时可解释。
- [ ] `clippy -D warnings` 与全量测试绿。
- [ ] ADR-015 例外清单为空，或每一项都有批准记录、独立模块与差分测试。

## 7. 实施拆解（建议入账，尚未改变现有计数）

> 本节是执行顺序与验收映射。截至 2026-11-30 已入账 T435—T437 与 Check 507—509；当前
> 账本为 437 条任务、509 项 Check、186 条 FR。T435—T437 已由 run `46342166493` 回填为
> `[x]`，Check 507—509 为 `[x]` + `[exercised]`。

| 批次 | 任务 | 内容 | 前置 | 验收 | 回退 |
|---|---|---|---|---|---|
| I1 版本升级 | T435 | 6 个 `Cargo.toml` 升 `=1.20001.0`；Cargo.lock；fetch 常量与哈希；CI 路径与缓存键；`bsd-duckdb.sh` 锁 v2.0.1；文档版本 | 下载 2.0.1 资产并复算哈希 | TB-01 全部判据 | 单提交回退到 2.0.0 目录与锁定 |
| I2 工具迁移 | T436 | 新增不链接 DuckDB 的 Rust 构建前置工具；迁移 fetch；benchmark 夹具改 CLI／Rust；删除 Python duckdb 依赖与 CI 安装；BSD 构建产出 CLI | I1 的哈希与 CLI 资产 | TB-02、TB-03 判据 | 保留旧脚本一个批次，双跑对照后删除 |
| I3 门禁与收口 | T437 | 新增零 Python DB 契约测试；版本一致性检查；计数／追溯／CHANGELOG；发布包安装验证 | I1、I2 | TB-03 门禁、全链绿 | 门禁失败即阻断合入 |
| I4 基线登记 | T438 | 把 TB-04、TB-05 写入 spec／AGENTS／checklist；回填 CodeQL 运行号与 unsafe 证据 | 无 | TB-04、TB-05 判据 | 文档回退不影响代码 |

**ADR 需求**：

- I1 在 ADR-034 追加修订记录（版本从 2.0.0 到 2.0.1），不新开 ADR；
- I2 新开 ADR（新增不链接 DuckDB 的构建前置 crate、数据库工具链形态变更），
  并在 ADR 中登记正负和解、失效条件与复审命令；
- I3 的门禁若只增加测试、不新增 crate，可在 I2 的 ADR 中一并登记；
- I4 引用 ADR-103 与 NFR-215，不新开 ADR。

## 8. 文档与追溯同步

实施或登记本修订时，下列位置必须同步，缺一即视为未完成：

| 位置 | 动作 |
|---|---|
| `specs/001-whcode-harness/spec.md` | 顶部注明本修订书为基线修订；实施时新增 FR 或修订既有 FR |
| `specs/001-whcode-harness/tasks.md` | 已追加 T435—T437，引用 TB 编号与验收判据 |
| `specs/001-whcode-harness/checklist.md` | 追加可判定 Check，更新计数声明 |
| `AGENTS.md` | 全局编程要求与数据库工具链边界；CodeQL Rust 必选 |
| `docs/adr/ADR-034...` | 追加 2.0.1 修订记录 |
| `docs/adr/ADR-103...` | 无需改决策；若 rust 语言变更则追加修订记录 |
| `CHANGELOG.md` | 记录修订书与实施批次 |
| `docs/guides/software-engineering-process.md` | 实施后同步任务／Check／FR 计数声明 |

## 9. 未决与待验证

| 项 | 状态 | 取得方式 |
|---|---|---|
| Windows 2.0.1 shared-libs 与 CLI 的 SHA256／字节数 | 已取得 | Release API digest 与本机复算一致 |
| FTS 扩展 2.0.1 的 URL 与哈希 | 已取得（amd64／arm64） | 本机下载、gzip 校验、复算哈希 |
| 2.0.0 数据库文件在 2.0.1 下的兼容性 | 已实测 | schema v6 旧库读取、写入、CHECKPOINT，产品入口备份后迁移到 v18 |
| FreeBSD 2.0.1 源码构建与 CLI 产出 | 未实测 | `bsd-duckdb.sh` 实跑，读证据文件 |
| NetBSD 2.0.1 源码构建 | 未实测 | 按 ADR-082 专项通道 |
| 去 Python 后 10 万事件夹具的耗时与内存 | 未测 | `seed_fixture` 已迁移；规模耗时未记录 |
| 第三方依赖内部 unsafe 清单 | 未审计 | `cargo tree`＋依赖审查；不承诺为零 |
| CodeQL rust job 的最新运行号 | 已有历史证据，需回填当前 | GitHub Actions API |

## 10. 实施状态（2026-11-30）

| 条目 | 状态 | 证据 | 未取得 |
|---|---|---|---|
| TB-01 | 已由 CI 回填 | `doctor` 报 `v2.0.1`；store 201/201；旧库 schema v6→v18；run `46342166493` 的 Windows／ARM64／FreeBSD 全 success；`artifacts/duckdb-2.0.1-upgrade-2026-11-30.txt` | 回退演练、NetBSD 2.0.1 构建 |
| TB-02 | 已由 CI 回填 | `whcode-dev` clippy 零告警；Windows／ARM64 fetch 与 FreeBSD 源码 CLI 产出在 run `46342166493` success | 无 |
| TB-03 | 已由 CI 回填 | 零 Python 契约 2/2；requirements、CI 与脚本清零；run `46342166493` 的 measurements success | 无 |
| TB-04 | 已实现 | CodeQL run `46342166440` 三语言 success；0 条 open | 无 |
| TB-05 | 已实现 | `layering` 6/6；活代码实际 unsafe 为 0 | 无 |

账本：T435—T437 已勾选；Check 507—509 为 `[x]` + `[exercised]`，证据为 run
`46342166493`（平台验证）与 `46342166440`（CodeQL）。本地结果与 CI 结论均已回填。

## 11. 参考

1. DuckDB v2.0.1 release：<https://github.com/duckdb/duckdb/releases/tag/v2.0.1>
2. `duckdb` crate 1.20001.0：<https://crates.io/crates/duckdb/1.20001.0>
3. 《WHCode 技术任务书 v3.0》：`specs/001-whcode-harness/source-whcode-taskbook-v3.md`
4. ADR-034：`docs/adr/ADR-034-duckdb-2-feature-adaptation.md`
5. ADR-042：`docs/adr/ADR-042-duckdb-connection-thread-budget.md`
6. ADR-103：`docs/adr/ADR-103-code-scanning-advanced-setup.md`
7. NFR-215：`specs/001-whcode-harness/spec.md`
8. AGENTS §5.1／§5.2：CI action 版本铁律、Code Scanning 零告警铁律
