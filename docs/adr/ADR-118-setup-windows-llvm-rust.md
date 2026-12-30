# ADR-118：setup-windows-llvm.py 迁移 Rust 化（路线 B：curl 下载＋系统 tar 解包）

- **状态**：已批准（2026-12-05，用户批准路线 B 与本批实施；依据为
  `artifacts/setup-windows-llvm-migration-design-20261205.md`）
- **关联**：ADR-107（工具链 Rust-only 与 Python 禁令）、ADR-010（固定版本／SHA256 双因子校验）、
  ADR-069（工具链 1.100）、ADR-073（Windows gnullvm 口径）、ADR-074（ARM64 交叉）、
  ADR-013（平台边界）、ADR-116（whcode-dev 依赖面约束）、G5-02 批次；
  `docs/guides/rust-toolchain-policy.md` §2／§4
- **上游依据**：`fetch-duckdb.py`／`fetch-duckdb.rs` 的既有同构先例（curl 下载＋SHA256 自算＋
  §1.4 安全成员校验＋`WHCODE_TOOLCACHE` 缓存约定）；GitHub `windows-latest`／`windows-11-arm`
  镜像自带 `tar.exe`（bsdtar／libarchive，原生支持 zip）与 `curl`；RFC 7937（bsdtar 路径安全）
  无关——本 ADR 的解包安全判定由 Rust 自持，不依赖 tar 的内部闸

## 1. 问题

`.github/scripts/setup-windows-llvm.py`（311 行）是 Windows 验收／交付链安装 llvm-mingw（UCRT
x86_64 宿主包，内含 aarch64／armv7／i686 交叉编译器）与 rustup gnullvm 工具链的唯一入口，被
10 处 CI 调用点引用（`codeql.yml` 1、`platform-verification.yml` 8、`build-release.yml` 2，
含 ARM64 交叉形态）。它是 `build-release.yml`／`platform-verification.yml` 上**最后几处被执行
Python 的步骤之一**，与 ADR-107“工具链禁用 Python、一律 Rust”的方向相悖。

迁移它有两个具体障碍：

1. **下载与解包的能力来源**：Rust 标准库无 HTTP 客户端、无 zip 解析。要么引入 HTTP ＋zip crate
   （路线 A），要么复用系统 `curl` 与 `tar`（路线 B），要么自写 zip 中央目录解析（路线 C）。
2. **`whcode-dev` 的依赖面约束**：`whcode-dev` 按 Cargo.toml 约定刻意压低依赖面（`rustls` 设为
   可选特性，ADR-116），新增 crate 会扩大 `cargo vet`／deny／SBOM 审计面，并在 ARM64 lane 增加
   编译风险。

设计草案（2026-12-05）三路线对比后**推荐路线 B**，用户 2026-12-05 批准路线 B 与本批实施。

## 2. 决策

1. **路线 B（curl 下载＋系统 tar 解包，Rust 自持校验与编排）**：把 `setup-windows-llvm.py` 迁为
   `whcode-xtask` 的子命令 `setup-windows-llvm`（模块
   `crates/whcode-dev/src/bin/xtask/setup_windows_llvm.rs`），与 `fetch-duckdb` 完全同构：
   - **下载**：`curl --fail --silent --show-error --location --proto =https --tlsv1.2
     --max-time 600 --output <tmp> --url <url>`，先写 `*.part` 再原子改名（Windows rename 不覆盖，
     先删旧缓存）。Rust 侧在拼 URL 前于**进程内**预检 scheme 为 `https` 且 host 在白名单
     （`github.com`／`objects.githubusercontent.com`／`ghfast.top`），HTTP 只走 https。
   - **校验**：SHA256＋字节数双因子（`ARCHIVE_SHA256`／`ARCHIVE_SIZE`），常量逐字搬移，不换版本；
     `sha2` 流式分块（1 MiB）自算，不把整包读进内存；校验失败即中止，不写半成品（ADR-010）。
   - **解包**：**两段式**——先 `tar -tf <zip>` 列成员，Rust 按 §1.4 逐成员拒绝绝对路径、`..` 穿越、
     反斜杠、盘符成员名；通过后再 `tar -xf <zip> -C <cache_dir>`。任何校验失败即中止，不静默回退。
   - **rustup**：`rustup toolchain install <name> --profile minimal --component rustfmt
     --component clippy`（刻意**不传** `--no-self-update`），`rustup target add <target>
     --toolchain <name>`（仅传 target 时）；工具链名／目标三元组走字符白名单（拒绝前导 `-` 与分隔符）。
   - **环境写入**：仅在 `GITHUB_PATH`／`GITHUB_ENV` 环境变量存在时追加（LF），否则打印“不在
     GitHub Actions 中”提示；`--print-env` 输出与 Python 同形的四行 PowerShell 导出块。
   - **缓存目录**：`WHCODE_TOOLCACHE` 覆盖，默认系统临时目录下 `whcode-toolcache`（同 Python）。
2. **CLI 契约与 parity**：参数（`--print-env`／`--rustup-toolchain`／`--rustup-target`／`--mirror`）
   与 Python 逐一对齐；`--mirror` 缺省取 `WHCODE_GH_MIRROR`。为可测性新增 `--selftest`（纯逻辑安全
   闸／白名单／参数解析正负样本，不下载、不解包）与 `--cache-dir`（覆盖缓存目录，便于 parity
   测试指向同一缓存）。**退出码**：内部失败落 1（对齐 Python `fail`），参数错误落 2（`whcode-xtask`
   顶层对 `Err` 的约定），`--selftest` 通过落 0。
3. **零新依赖**：不引入任何 crate。下载走 `curl`、解包走系统 `tar`，均为子进程；`sha2` 已是
   `whcode-dev` 直接依赖。子进程经既有的 `child.rs::run` 编排（限时回收，补 Python `subprocess.run`
   无超时的短板）。
4. **不触碰**：ADR-073／074（llvm-mingw／gnullvm 口径）不改，只搬移常量；ADR-010（双因子校验）
   不改，口径延续。Python 脚本在对照期保留，删除按 ADR-107 §3.4“切换 CI 后删除”执行（须用户明示）。

## 3. 形式审查（正负和解、三重时间）

- **正面**：与 `fetch-duckdb` 共享一套心智模型（curl＋SHA256＋安全成员校验＋缓存约定），维护成本
  最低；零新依赖，不动 `cargo vet`／deny／SBOM 基线，不在 ARM64 lane 增加编译风险（对齐 ADR-116
  压低 `whcode-dev` 依赖面的初衷）；判定（SHA256、路径穿越、必需二进制、rustup 名白名单）全在
  Rust 内，curl／tar 只是适配层，不越“Shell 只作 CI 胶水”的红线（ADR-107 §2）；本地与 CI 同源。
- **负面**：引入**对系统工具的运行时假设**——runner 须有 `curl` 与 `tar`（bsdtar，支持 zip）；
  `tar` 解包不经 Rust 的路径闸，安全边界靠“先列后解”的两段式兜住；`child.rs::run` 的 stdout
  缓冲上限（4 MiB）对 `tar -tf` 成员列表是充足的失控保护（llvm-mingw 列表远小于此），但属隐式约束。
- **承担者**：G5-02 批次实现子代理；等价对照与 CI 首跑验证由 platform-verification 的 Windows
  构建矩阵承担；Python 脚本保留到对照通过再删。
- **过去来源**：llvm-mingw 由 ADR-073 引入，gnullvm 工具链口径由 ADR-073／074 确立，`fetch-duckdb`
  已把 curl＋SHA256＋安全解包的口径迁入 Rust。
- **现在证据**：常量逐字搬移单测、`--print-env` 四行与 Python 逐字对照（仅换行差异）、成员名安全闸
  正负样本、`--selftest`、双因子判据、rustup 名白名单、参数解析退出码均由
  `crates/whcode-dev/tests/setup_windows_llvm_module.rs` 覆盖并通过；CI 调用点改用等价命令。
- **将来失效条件**：见 §4。

## 4. 已知限制与系统工具假设（含失效条件）

- **系统 tar（bsdtar）假设**：本 ADR 依赖 runner 上有 `tar`（bsdtar／libarchive，原生支持 zip）。
  GitHub `windows-latest`／`windows-11-arm` 镜像均带 `tar.exe` 与 `curl`，本地 Windows 10+ 同。
  **失效条件**：GitHub 更换 `windows-latest`／`windows-11-arm` 镜像且移除 tar，或 tar 版本回退到
  不支持 zip 的形态——`tar -tf`／`tar -xf` 失败即显式报错中止（不静默回退）。**兜底**：`--selftest`
  在 CI 首跑即暴露 tar 假设；长期兜底转路线 A（引入 zip crate）。另注：bsdtar 在列成员时可能把
  反斜杠归一为正斜杠，故 §1.4 的“反斜杠”负样本主要防 Python 直读 zip 时的成员名；本路线的反斜杠
  防线落在“两段式先列后解”，而**首要信任锚是 SHA256 已校验的官方归档**（成员安全闸为纵深防御）。
- **系统 curl 假设**：依赖 runner 有 `curl`（GitHub Windows 镜像自带，Windows 10+ 自带）。失效条件
  ＝镜像移除 curl，子进程启动失败即报错。
- **退出码口径**：本子命令内部失败落 1、参数错误落 2、成功落 0，与 Python parity；若后续要统一到
  `whcode-xtask` 的单一约定，须走变更记录并同步等价证据。
- **PATH 生效不可本地单测**：`--print-env` 的打印内容可逐字对照（已做），但“写入 `GITHUB_PATH`/
  `GITHUB_ENV` 后后续步骤真的拿到 PATH 与 `RUSTUP_TOOLCHAIN`”无法在单测复现，由 platform-verification
  的 Windows 构建矩阵隐式验证（后续 `cargo build` 能找到 `x86_64-w64-mingw32-clang` 即证明生效），
  登记为人工缺口。
- **`child.rs::run` stdout 缓冲**：成员列表读取受 4 MiB 上限约束（充足）；不解包解压后内容，只列名。

## 5. 替代方案（不选理由）

- **路线 A（引入 HTTP 客户端 ＋ zip crate）**：下载复用既有 `ureq` 边则下载侧零增量，但解包须新增
  `zip` crate（含 `flate2` 等传递依赖）并纳入 `cargo vet`／deny／SBOM；且须核实 `zip` crate 默认
  拒绝穿越成员，不足处在 Rust 侧再包一层 §1.4 校验。**不选**：扩大依赖面与 ARM64 lane 编译风险，
  与 ADR-116 压低 `whcode-dev` 依赖面的初衷相悖；仅在路线 B 的 tar 假设成为硬约束时才转 A。
- **路线 C（自实现 zip 中央目录解析）**：零新依赖（`flate2` 已有），但**自研 zip 解析器是本批次
  最大的新增攻击面**——zip 格式边角（data descriptor、64 位 EOCD、zip64、编码标志、STORED vs
  DEFLATED 混合、目录项、symlink）须全责，测试面远大于 A／B；`check_release.rs` 只有 EOCD 扫描先例，
  无完整抽取先例。**不选**：攻击面与实现成本相对收益过高，与 ADR-107“降低供应链面与维护成本”相悖。

## 6. 复审触发（绑定命令＋判定规则）

1. `cargo tree -p whcode-dev --depth 1` 出现 `zip`／`ureq` 等解包／HTTP 依赖 ⇒ 依赖面被扩张，触发复审。
2. `.github/workflows/**` 出现 `setup-windows-llvm.py` 的未登记调用（`toolchain_no_python` 门禁失败）
   ⇒ 触发复审。
3. `cargo run -p whcode-dev --bin whcode-xtask -- setup-windows-llvm --selftest` 非 0，或
   `cargo test -p whcode-dev --test setup_windows_llvm_module` 失败 ⇒ 等价判定弱化，阻断合入。
4. `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- setup-windows-llvm --print-env` 与
   `cargo run -p whcode-dev --bin whcode-xtask -- setup-windows-llvm --print-env`（同缓存、同工具链）
   在 LF 归一后不逐行一致 ⇒ 触发复审 parity。
5. CI 某 Windows 步骤 `tar -tf`／`tar -xf` 报 “不支持 zip” 或 “找不到 tar” ⇒ 路线 B 的 tar 假设
   失效，转路线 A 并回滚该调用点为 Python（脚本保留期）。

## 修订记录

- **2026-12-05（首版）**：确立路线 B（curl 下载＋系统 tar 两段式解包，Rust 自持双因子校验与安全
  成员校验、零新依赖），CLI 与 Python parity、退出码口径、系统工具假设与失效条件、替代方案 A／C；
  批准依据为用户 2026-12-05 对路线 B 与本批实施的批准，来源为设计草案
  `artifacts/setup-windows-llvm-migration-design-20261205.md`。

## 6. 修订记录

- **2026-12-30（ADR-147，用户批准）**：§2 缓存目录口径修订——`resolve_cache_dir` 优先级保持
  `--cache-dir` ＞ `WHCODE_TOOLCACHE` ＞ 默认值，默认值由系统临时目录 `whcode-toolcache` 改为仓库内
  `local/toolcache`（受 `.gitignore` 排除，跨清理稳定、不落系统 TEMP）。CI 工作流显式导出
  `WHCODE_TOOLCACHE: ${{ runner.temp }}/whcode-toolcache`，因此 `actions/cache` 路径与既有缓存不失效。
  旧版本工具链缓存纳入 `whcode-xtask clean --scope toolchain` 回收集，当前锁定版本（`LLVM_MINGW_VERSION`）
  及其正在使用的缓存目录永不删除。复审触发：CI runner 不再支持 `WHCODE_TOOLCACHE` 显式传入或
  仓库检出目录不可写时。

