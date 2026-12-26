# ADR-141：工具链铁律——全仓 LLVM 原生、淘汰 MSVC 通道、禁 GNU

- **状态**：已批准（2026-12-26 用户指令“不使用 gnu 工具，尽量使用 llvm 原生，写入铁律”；用户进一步确认淘汰 MSVC 通道）
- **来源**：用户指令；ADR-073（Windows gnullvm 迁移）；ADR-074（ARM64 交叉）；ADR-069（工具链版本锁定）；D-01（禁 GNU 工具链）；
  Rust 平台支持官方页与 `channel-rust-1.100.1.toml`／`channel-rust-1.101.0.toml` manifest 实测（2026-12-26）；
  llvm-mingw 20261104 release 资产 digest 实测
- **责任人**：平台矩阵负责人、工具链负责人、平台验证负责人
- **退出条件**：上游弃用 `aarch64-pc-windows-gnullvm` 目标或 llvm-mingw 停止发布 ARM64 宿主包时，按“回退方案”重开评估；
  新平台或新依赖引入非 LLVM 工具时复审本铁律边界。

## 1. 背景与矛盾

1. **既有约束只禁 GNU，未收口“LLVM 原生优先”**：D-01 修订与 ADR-073 把 Windows 验收目标换成
   `x86_64-pc-windows-gnullvm`（lld 链接、clang 编译 C 依赖），口径是“不使用任何 GNU 工具链”。但 MSVC 通道仍保留为
   回退（`x86_64-pc-windows-msvc`、`aarch64-pc-windows-msvc` 目标与 `link.exe`），ARM64 交付链（ADR-074）也靠
   `aarch64-pc-windows-msvc` 主机交叉出 gnullvm 目标。用户要求把“尽量使用 LLVM 原生”从口径升级为**铁律**。
2. **ADR-074 的 ARM64 宿主假设已过时**：ADR-074（2026-11-15）记“rustup 没有 `aarch64-pc-windows-gnullvm` 宿主工具链，
   gnullvm 宿主只有 x86_64”。2026-12-26 复核一手来源推翻该假设：
   - Rust 平台支持官方页把 `aarch64-pc-windows-gnullvm` 列为 **Tier 2 with Host Tools**；
   - `channel-rust-1.100.1.toml` 与 `channel-rust-1.101.0.toml` 均含 `[pkg.rust.target.aarch64-pc-windows-gnullvm]`、
     `[pkg.cargo…]`、`[pkg.clippy-preview…]` 宿主包。
   即 ARM64 可以**原生**跑 gnullvm 宿主工具链，不再需要 msvc 主机交叉。
3. **llvm-mingw 具备 ARM64 宿主包**：llvm-mingw 20261104 release 含 `llvm-mingw-20261104-ucrt-aarch64.zip`
   （186,164,073 字节，SHA256 `7d7f8387a8706639b0b47a629d6e23f8b3ef9acce67e9832b8cd4c5bb2816eab`），
   内含 `aarch64-w64-mingw32-clang`，是 ARM64 原生的 LLVM C 工具链。
4. **矛盾**：用户要“只用 LLVM 原生、写入铁律”，而仓库现状是“Windows 验收已 LLVM 原生，但 MSVC 通道仍存在于
   回退目标、链接器、工具链名与 ARM64 交付链”。若只把口号写进 AGENTS 而不改配置与 CI，铁律不可判定、会留漂移。

## 2. 决策（铁律条款，逐条）

### 2.1 铁律本体

- **R1（工具链 LLVM 原生）**：Windows 构建链的全部环节——rustc 后端目标、C 依赖编译、链接、归档——只使用
  LLVM 系列工具（rustc gnullvm、llvm-mingw 的 clang／lld／llvm-ar）。不得出现 GNU 组件
  （gcc／g++／ld／binutils／gmake）作为 Windows 构建工具。
- **R2（淘汰 MSVC 工具链通道）**：不再使用任何 `*` 目标三元组的 msvc 作为**编译或链接工具链**；
  `.cargo/config.toml` 不设 msvc 目标段；CI 不安装、不引用 msvc 工具链名；`rust-toolchain.toml` 只锁版本号、
  主机三元组一律为 gnullvm。
- **R3（ARM64 改原生）**：ARM64 交付通道由“msvc 主机交叉 gnullvm 目标”改为“`aarch64-pc-windows-gnullvm`
  宿主工具链原生构建”。CI 的 `windows-arm64` lane 装 `1.100.1-aarch64-pc-windows-gnullvm` 宿主工具链；
  `setup-windows-llvm` 按宿主架构选择 llvm-mingw 包（x86_64 用 `ucrt-x86_64.zip`，aarch64 用 `ucrt-aarch64.zip`）。
- **R4（边界：库不是工具链）**：DuckDB 官方只发布 MSVC 编译的 C ABI 载荷（`.lib`／`.dll`），这是**预编译库**
  不是工具链。`vendor/duckdb/**` 的载荷目录名、`payload_triple` 映射、`DUCKDB_LIB_DIR` 一律保留 msvc 标识；
  lld 链接 MSVC 导入库的行为不变。门禁不得把载荷标识误判为工具链违规。
- **R5（BSD 证据通道豁免）**：FreeBSD／NetBSD 等平台的系统包管理器提供的编译器（如 NetBSD pkgsrc 的 gcc12、
  bsd-duckdb.sh 的 gmake）属平台证据通道，不进入 Windows 验收结论（ADR-013），不受 R1 约束；本铁律只约束
  Windows 构建链与仓库自有构建配置。
- **R6（可判定门禁）**：新增 `whcode-xtask toolchain-llvm-only`，扫描 `.cargo/config.toml`、`.github/workflows/*.yml`
  与仓库构建脚本，判定 R1—R3；公理表登记 `COH-A4-04`（`delegate:rust:toolchain-llvm-only`）。

### 2.2 正负和解

- **正面**：Windows 与 ARM64 两条 lane 统一在 LLVM 工具链上，消除“两套 Windows 工具链”的口径差；
  ARM64 从 x64 模拟的 clang 改为原生 clang，运行证据仍为原生；GNU 组件在 Windows 构建链绝迹；
  铁律由程序门禁判定，不靠人工目测。
- **负面**：R2 淘汰 MSVC 回退后失去“msvc 通道可用”这一兜底；R3 把 ARM64 从交叉改为原生宿主构建，
  依赖上游 `aarch64-pc-windows-gnullvm` 宿主包的持续可用性；本机（x64）无法直接验证 aarch64 原生构建，
  只能交叉 `cargo check` 验证代码级可构建性，完整 ARM64 证据以 CI 的 `windows-arm64` lane 为准。
- **承担者**：一次性 MSVC 清理与 CI 改动由平台矩阵负责人承担；ARM64 原生构建证据由 CI 回填；
  门禁判定误伤载荷标识的风险由 R4 的精确边界规则承担。
- **和解理由**：正面是长期持续的工具链统一与可判定；负面均为一次性或有明确承担者的证据缺口，
  且可由“回退方案”恢复。

### 2.3 三重时间

- **过去**：D-01（2026-10-21）禁 GNU；ADR-073（2026-11-14）把 Windows 验收目标换 gnullvm；
  ADR-074（2026-11-15）因“无 ARM64 gnullvm 宿主”保留 msvc 主机交叉——该前提已于 2026-12-26 被上游
  Tier 升级推翻。
- **现在**：官方平台支持页与 1.100.1／1.101.0 manifest 双源确认 ARM64 gnullvm 宿主可用；llvm-mingw 20261104
  提供 ARM64 宿主包；本机复核成立。
- **将来失效条件**：上游把 `aarch64-pc-windows-gnullvm` 移出 Tier 2（失去宿主工具链）、或 llvm-mingw 停发
  ARM64 宿主包时，回退到交叉或重开 ADR-074 讨论。

## 3. 影响面（当前生效值清理清单）

| 文件 | 现状 | 铁律后 |
|---|---|---|
| `.cargo/config.toml` | 有 `[target.x86_64-pc-windows-msvc]`／`[target.aarch64-pc-windows-msvc]` 的 `/Brepro` | 删除两段（R2） |
| `.cargo/config.toml` | `[target.aarch64-pc-windows-gnullvm] linker = aarch64-w64-mingw32-clang` | 保留（R3 原生） |
| `setup_windows_llvm.rs` | `RUSTUP_TOOLCHAIN` 常量、ARCHIVE 仅 x86_64 | 按宿主架构选工具链名与 llvm-mingw 包 |
| `setup_windows_llvm.rs` 测试 | 断言 x86_64 工具链名 | 增 aarch64 宿主分支 |
| `platform-verification.yml` | `RUSTUP_TOOLCHAIN: 1.100.1-x86_64-pc-windows-msvc` 的 ARM64 交叉 check | 改 gnullvm 交叉（R2） |
| `platform-verification.yml` | arm64 lane 装 msvc 主机＋gnullvm 目标 | 装 aarch64-gnullvm 宿主（R3） |
| `build-release.yml` | arm64 lane `--rustup-toolchain 1.100.1-aarch64-pc-windows-msvc` | 改 aarch64-gnullvm 宿主（R3） |
| `package_windows.rs` | `AMD64_TARGETS`、`supported_arch` 含 msvc | 收缩（R2） |
| AGENTS／docs/matrices／specs | MSVC 回退通道表述 | 改为“已淘汰，载荷仍取 msvc”（R4） |

历史记录（CHANGELOG、artifacts/、docs/analysis/ 的快照）不改——三重时间口径，过去来源以可复现事实为准。

## 4. 形式审查（宪法原则 I）

R1—R3 解决的真实矛盾：a) 用户要求“只用 LLVM 原生、写入铁律”，而 MSVC 工具链通道仍存在于配置与 CI；
b) ADR-074 的 ARM64 交叉方案建立在一个已被上游 Tier 升级推翻的前提上，继续沿用是“为既有决策辩护”；
c) 没有程序门禁的铁律会退化为人工目测，与“门禁必须程序实施”冲突。三者都有真实代价，不是“为了新而新”。

## 5. 将来失效条件与复审触发（绑定命令 + 判定规则，ADR-046 口径）

- `rustup toolchain install <锁定版本>-aarch64-pc-windows-gnullvm` 失败且 CI 红 → 复审 R3（回退交叉方案）。
- `gh api repos/mstorsjo/llvm-mingw/releases` 不再含 `ucrt-aarch64.zip` → 复审 R3 与 setup 脚本。
- `whcode-xtask toolchain-llvm-only` 连续两轮 CI 零违规 → 评估是否把载荷标识（R4）之外的豁免全部收缩。
- 上游弃用 `aarch64-pc-windows-gnullvm` 目标 → 回退到 msvc 主机交叉并重开 ADR-074。
- 已知限制：aarch64 原生构建的完整运行证据只能在 CI `windows-arm64` lane 取得，本机 x64 只做交叉
  `cargo check` 验证代码级可构建性；`setup_windows_llvm.rs` 的 aarch64 包下载与 SHA256 校验以 CI 实跑为准。

## 6. 0 信任校验

- ARM64 宿主可用性：官方平台支持页（Tier 2 with Host Tools）与 1.100.1／1.101.0 官方 manifest 双源交叉；
  llvm-mingw ARM64 宿主包 SHA256 来自 GitHub release API digest，未以“曾发布”的旧知识为准。
- “库不是工具链”边界（R4）以 ADR-073 §3 实测（lld 链接 MSVC 导入库通过、`doctor --json` 报
  `duckdb_engine_version: v2.0.1`）为依据。
- CI 结论以 GitHub Actions 日志与 artifact 为准（ADR-037）；本机未取得 ARM64 原生运行证据前不写“通过”。
