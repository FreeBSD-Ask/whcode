# ADR-DB-BUILD：DuckDB 原生依赖的构建与分发方式

- **状态**：**已批准（M0 实测结项）**——取代“未定”，但平台覆盖为**部分结论**，见下
- **来源**：tasks.md T022/T023；《WHCode 技术任务书 v3.0》ADR-001（唯一默认持久化后端）、ADR-010（跨平台可构建与 DuckDB 原生构建分开验收）、R-01/R-02、research.md TBD-01
- **责任人**：M0 执行人（本机实测：Windows x86_64）
- **退出条件**：五平台各自取得“DuckDB 原生依赖可构建并运行”的实测结论，或形成明确 Go/No-Go 与阻塞记录

## 决策

DuckDB 以**官方预编译动态库**（而非源码构建）引入，理由有三：

1. 不再需要为构建 DuckDB 引入 C++ 工具链与 CMake 流程，减少平台构建面（R-01 风险收敛）；
2. 官方预编译包为 MIT 许可，可直接校验哈希（ADR-010 要求记录来源与补丁状态）；
3. 与用户决策一致：不使用任何 GNU 工具链，改用预编译产物（见 `docs/matrices/decisions.md` D-01）。

具体接法：`duckdb` crate（`default-features = false`）→ `libduckdb-sys` 的
`DUCKDB_LIB_DIR` 分支——该分支只做链接与头文件定位，不做源码构建。仓库侧：

| 组件 | 作用 |
|---|---|
| `crates/whcode-dev` | 按固定 URL + SHA256 拉取官方预编译包并解包到 `vendor/duckdb/<version>/`（不链接 DuckDB） |
| `.cargo/config.toml` `[env] DUCKDB_LIB_DIR` | 指向解包目录（相对仓库根；未拉取时构建**显式失败**） |
| `crates/whcode-store/build.rs` | 存在 `duckdb.dll` 的平台上把该文件复制到 `<profile>/` 与 `<profile>/deps/`，使二进制与测试进程能加载（按载荷存在性分流，不做平台判定，NFR-101） |
| `.gitignore` `/vendor` | 预编译二进制不入库；`PROVENANCE.txt` 留证 |

**禁止**在没有新 ADR 的情况下切换默认持久化后端，或以某平台构建困难为由静默降级（任务书封面约束、§9.1）。

## 实测证据（Windows x86_64）

| 项 | 值 |
|---|---|
| `duckdb` crate | `1.20001.0`（MIT，`rust-version = 1.88`） |
| crate → 引擎版本映射 | `1.20001.0` → DuckDB `2.0.1`（映射规则见 `libduckdb-sys` 的 `duckdb_version_from_pkg_version`） |
| 下载来源 | `https://github.com/duckdb/duckdb/releases/download/v2.0.1/duckdb-shared-libs-windows-amd64.tar.gz` |
| 归档 SHA256 | `d51f23831423b82418ee1d5bae324484f9fbe4a2c2424fa5b6be3392453c62ce`（20 136 584 字节；官方 Release API digest 与本机复算一致） |
| 载荷 SHA256（`duckdb.dll`） | `b20c708edfa245f313701d2a97be5c04d4c8fa1a12ae685d0db5f354fcff665d`（61 957 416 字节） |
| 归档成员 | `duckdb.dll`、`duckdb.lib`、`duckdb.h`、`duckdb_v2.h`、`duckdb_extension.h`、`duckdb_extension_v2.h`、`duckdb_static_extension.h` |
| 运行期引擎版本 | `v2.0.1`（`whcode doctor --json` 的 `duckdb_engine_version`，由 `SELECT version()` 实测） |
| CLI | 官方 `duckdb-cli-windows-amd64.zip`，`duckdb.exe` SHA256 `b2b1e558a07c2a5978d01b52b1738b1573019b79b701e497a1a11631324cd924`（62 862 632 字节），`SELECT version()` 返回 `v2.0.1` |
| 构建与冒烟 | `cargo build --locked --workspace` 通过；`cargo test -p whcode-store` 201/201 通过；`doctor --json` 报 `v2.0.1` |
| 工具链 | rustc 1.100.0（`x86_64-pc-windows-gnullvm`）、llvm-mingw 20261104 |

**上游补丁**：无。使用官方发布物原样，未做任何本地补丁。

**2026-11-14 增补（ADR-073）**：Windows 验收目标改为 `x86_64-pc-windows-gnullvm` 之后，仍使用本表
所列官方 MSVC 载荷——DuckDB 不发布 mingw 载荷，而 libduckdb 是 C ABI（`duckdb.h`）。实测：MSVC
导入库在 lld 下链接通过；gnullvm 产物的 `doctor --json` 报 `duckdb_engine_version: v2.0.0`、
`duckdb_error: null`；`duckdb.dll` 自身只导入 KERNEL32／RstrtMgr／WS2_32，无 vcruntime 依赖。
载荷目录名保持 `x86_64-pc-windows-msvc`，映射由构建前置工具（原 `fetch-duckdb.py`，现
`crates/whcode-dev` 的 `payload_target`）与 `.cargo/config.toml` 显式承担，禁止“就近匹配目录”。

## 各平台结论（V-001/V-002 的平台覆盖）

| 平台 | 目标三元组 | M0 结论 | 说明 |
|---|---|---|---|
| Windows x86_64 | `x86_64-pc-windows-msvc` | **通过（本机实测）** | 构建、冒烟四步、运行期引擎版本均已取得证据 |
| FreeBSD | `x86_64-unknown-freebsd` | **阻塞** | 官方**无**预编译包；须由 `pkg`/ports 提供，或以 `bundled-cmake` 源码构建。本机无 FreeBSD 环境，未取得运行证据 |
| NetBSD | `x86_64-unknown-netbsd` | **阻塞** | 同上 |
| OpenBSD | `x86_64-unknown-openbsd` | **不适用（已移出原生安装目标）** | 平台承诺修订为“经 WHCode 内置 SSH 客户端控制”，见 `decisions.md` D-13 |
| DragonFly BSD | `x86_64-unknown-dragonfly` | **不适用（同上）** | 同上 |

**交叉检查的边界（重要）**：`cargo check --target x86_64-unknown-{freebsd,netbsd}` 只做类型检查，
**不链接**，因此它证明的是“代码级兼容”，**不能**证明 DuckDB 原生库在该平台可构建或可运行
（ADR-010、G-01 明确禁止以交叉编译代替运行验证）。BSD 侧的 V-002 结论在取得真实平台环境前保持**阻塞**。

## 替代方案

- **`bundled` / `bundled-cmake` 源码构建**：需要目标平台的 C/C++ 编译器与 CMake；BSD 侧仍需
  `cc`/`cmake` 且构建耗时长。保留为 BSD 平台的候选路径（当 `pkg` 提供的 DuckDB 版本与 crate
  要求的 `2.0.1` 不一致时，源码构建是唯一可控选择）。
- **系统包管理器（`pkg install duckdb`）**：省去下载与校验，但版本由 ports 树决定，可能与 crate
  绑定版本不匹配；采用前必须先核对 `duckdb.h` 的 ABI 版本。
- **改用其他嵌入式数据库**：被任务书封面约束与 §9.1 否决（须先有批准 ADR 与 Go/No-Go 决策）。

## 影响

- 约束 crate：`whcode-store`（唯一静态链接点）、`whcode-bin`（`doctor` 报告运行期引擎版本）。
- 构建前置：任何构建/测试前必须先执行
  `cargo run --locked --quiet -p whcode-dev -- fetch-duckdb`，否则 cargo 会因
  `DUCKDB_LIB_DIR` 指向不存在的目录而显式失败（这是刻意的失败模式，避免静默改用其他后端）。
- CI：`.github/workflows/*.yml` 需在构建前加入拉取步骤（Windows 用 `record_deps.py` 同源逻辑；
  BSD runner 需改为 `pkg` 或源码构建，属后续真实平台验证项）。
- 遗留项：BSD 侧 V-002 证据缺失；`docs/matrices/platform-matrix.md` 与 `artifacts/m0-report.md`
  必须如实登记为阻塞，不得标记为“已交付”。

## 修订记录

- **2026-10-24（DuckDB 2.0.0 升级，关联 ADR-034）**：引擎由 `1.5.6` 升至 `2.0.0` LTS，crate 由
  `1.10506.1` 升至 `1.20000.0` 并改为精确锁定。Windows 官方资产由 `libduckdb-windows-amd64.zip`
  改为 `duckdb-shared-libs-windows-amd64.tar.gz`（SHA256 `2b831691…b95f`，19 833 650 字节），
  解包改为先校验 SHA256、再拒绝绝对路径与 `..` 的 tar.gz 安全解包；归档成员与 `duckdb.dll`
  SHA256、字节数见上表。默认存储格式为 v69；项目处于开发期，不承诺读取 1.5.6 旧库，也不提供
  降级或格式转换，旧库直接删除或重建。BSD 平台结论不变：无官方预编译包，继续走 `pkg`/`ports`
  或 `bundled-cmake`，版本须与 crate 绑定的 2.0.0 对账。原 ADR 中的 `ci/fetch-duckdb.py`
  路径按磁盘事实更正为 `.github/scripts/fetch-duckdb.py`。

- **2026-11-30（DuckDB 2.0.1 升级与构建前置迁移，任务书 v3.1 TB-01／TB-02）**：引擎由
  `2.0.0` 升至 `2.0.1`（2026-11-20 发布的 bug fix release），crate 由 `1.20000.0` 升至
  `1.20001.0`。Windows amd64／arm64 shared-libs 与 CLI 资产以 GitHub Release API 的
  sha256 digest 与本机复算值双重核对；FTS 扩展 amd64／arm64 均取得完整包并登记（arm64
  此前“下载不完整”的记录关闭）。下载、校验与安全解包由新增的 `crates/whcode-dev`
  （不链接 DuckDB）承担，删除 `.github/scripts/fetch-duckdb.py`；CI 与文档命令改为
  `cargo run --locked --quiet -p whcode-dev -- fetch-duckdb`。FreeBSD 源码构建同批锁
  `v2.0.1`（提交 `8d78114e90a53823803660bf821f6073ac87da8c`），并开启 CLI 构建；该平台
  实测仍待 CI 回填。验证：`doctor --json` 报 `v2.0.1`、store 201/201 通过、CLI
  `SELECT version()` 返回 `v2.0.1`。2.0.0 旧库兼容性未实测前登记为缺口，不得声称“无缝兼容”。

- **2026-11-30 ARM64 CI 修正**：首次推送后 `platform-windows-arm64` 在“拉取并校验预编译
  DuckDB”步骤失败——`whcode-dev` 的 `ureq` → `ring` C 依赖在 ARM64 runner 上找不到
  `assert.h`（`clang --target=aarch64-pc-windows-msvc` 缺 MSVC 头路径）。传输改用系统
  `curl`（Windows 10+ 自带；BSD 与 CI 亦有），Rust 仍负责 SHA256／字节数校验、安全解包与
  `PROVENANCE`；ARM64 不再编译 `ring`。已知限制：运行环境必须提供 `curl`；缺失时工具以
  可操作错误退出，不静默降级。该修正同时覆盖 x86_64 与 ARM64 两条 Windows 通道。

- **2026-11-30 FreeBSD 构建修正**：run `46336329626` 的 FreeBSD 通道在源码构建后
  `cp libduckdb.so*` 失败——`-DBUILD_SHELL=ON` 后 CLI 输出名也是 `duckdb`，Ninja 把
  `--target duckdb shell` 的 `duckdb` 解析为 CLI 可执行文件，共享库 target 未构建。
  改为默认 `all`（同时含共享库、静态库、扩展与 CLI），并保留 `BUILD_UNITTESTS=OFF`；
  该平台结论待新提交 CI 回填。

## 已知限制与失效条件

- 已知限制：DuckDB 以官方预编译动态库引入，仅 Windows x86_64 有实测；BSD 无预编译包须源码构建；平台覆盖为部分结论；预编译二进制不入库（`/vendor` 忽略）。
- 失效条件：五平台各自取得“原生依赖可构建并运行”的实测结论、DuckDB 官方停止提供载荷，或需切换分发方式时复审。
