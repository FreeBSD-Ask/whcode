# WHCode 代理协作说明（AGENTS.md）

> 本文件面向在本仓库工作的 AI 编码代理（Claude Code、Codex、Trae、Cursor 等），
> 作用等价于 `AGENTS.md` / `CLAUDE.md`。它是**入口与目录**：列出必读路径、命令与完成定义，
> 不复制规范正文，不承担最终裁定。
>
> **权威层级**（2026-11-17 用户指令，ADR-086）：
> 1. **公理最高**：`specs/001-whcode-harness/coherence/axioms.toml` 的 `COH-` 条目与
>    `docs/guides/axiom-system.md` 的 45 条目录。条款与公理冲突时，以公理为准并修订条款；
>    新增硬约束必须能归入公理，或在公理表登记（不可判定项走 `registered`）。
> 2. **规则正文**：`specs/`、`docs/adr/`、`docs/guides/` 的具体条款与门禁脚本——公理的实例。
> 3. **本文件**：入口与目录，只指向上述两层的正文；与正文冲突时以正文为准。
> 4. **软件工程理论（哲学与方法论）**：`docs/guides/software-engineering-process.md`、
>    `philosophy.md`、`standards-baseline.md` 与 ISO／IEEE 文献——为公理提供来源、解释与
>    复审理由，不直接裁定仓库事实；其结论转化为公理或条款后才生效（ADR-045）。
>
> 冲突判定顺序：公理 ＞ 规则正文 ＞ 本文件；方法论只在解释与复审中使用。层级声明由公理
> `COH-M1-06` 在 `pre` 阶段校验。

**最后更新**：2026-12-30 | **适用版本**：`0.1.2`（预发布 `v0.1.2-pre.1`；最新正式版 `0.1.1`）

## 1. 项目定位与硬边界

WHCode 是 Rust 原生、本地优先的 LLM 编码 Harness：单文件 DuckDB 持久化、事件可追踪、
规格驱动门禁、TUI/CUI/Web/SSH 多前端共享同一应用服务。

当前硬边界（不得自行放宽）：

- **工具链铁律：全仓 LLVM 原生，禁 GNU，淘汰 MSVC 工具链通道**（ADR-141，2026-12-26 用户指令
  “不使用 gnu 工具，尽量使用 llvm 原生，写入铁律”；用户批准淘汰 MSVC 通道）。Windows 构建链的全部环节
  ——rustc 后端目标、C 依赖编译、链接、归档——只使用 LLVM 系列（rustc gnullvm ＋ llvm-mingw 的
  clang／lld／llvm-ar）；Windows 两条 lane 统一为 gnullvm，`*msvc` 不再作编译或链接工具链，`.cargo/config.toml`
  不设 msvc 目标段、CI 不装不引 msvc 工具链名。gnullvm 的 ABI 前缀虽为 GCC 兼容，工具链本身是 LLVM 系列，
  **不属于 GNU 工具链**；**例外**：DuckDB 官方载荷为 MSVC 编译的 C ABI 库（`.lib`／`.dll`），lld 可链接，
  属库不是工具链，`vendor/duckdb/**` 的 msvc 载荷标识保留；门禁 `whcode-xtask toolchain-llvm-only`
  判定（公理 `COH-A4-04`）；
- 唯一验收目标：**Windows 11 amd64**，目标三元组 `x86_64-pc-windows-gnullvm`（ADR-073，2026-11-14 用户指令
  “仓库目标也换 gnullvm”；
  旧 `x86_64-pc-windows-msvc` 已按 ADR-141 淘汰为工具链通道，仅作为 DuckDB 载荷标识保留）。gnullvm 属 LLVM 系列；
- **Windows ARM64 为构建交付目标**（`aarch64-pc-windows-gnullvm`，**ADR-141 修订**：原 ADR-074 的
  “无 ARM64 gnullvm 宿主”前提已被上游 Tier 2 with Host Tools 推翻，故由 msvc 主机交叉改为
  **aarch64-gnullvm 宿主原生构建**）：产出 arm64 发布包，
  CI `windows-arm64`（原生 `windows-11-arm` runner）结果只作平台证据，**不进入验收**；
- **不支持任何 32 位平台**；
- **FreeBSD 为完整平台证据通道（硬门禁）**（2026-10-31 用户指令，ADR-013 修订）：platform-verification.yml 的
  FreeBSD job 随 `main` 全量构建（含 GUI／bin）、全量测试、三门（进程组／store／SSH 回环）
  与 TUI/Web 冒烟，任一失败即红；系统依赖允许取自 FreeBSD ports／latest pkg。
  其中 `extreme_scale`（1M 事件）按 ADR-082 移出推送路径、由每周专项覆盖（2026-11-16 用户批准）。
  **不作验收结论**（验收仍为 Windows 11 amd64）；性能分位数未取得（perf 通道仍仅 Windows）；
  2026-11-17 用户批准（ADR-083）：FreeBSD 同时为**构建交付目标**——build-release.yml 的
  `package-freebsd` lane 随 tag／手动产出 `whcode-<v>-freebsd-amd64.tar.gz`（tar.gz＋
  sha256，RPATH=$ORIGIN 随包带 libduckdb.so），VM 内仓库外安装验证＋冒烟后挂 GitHub
  Release；首个实跑证据已回填（Check 464）；
- NetBSD 在 GitHub CI 由**每周 schedule 与手动 dispatch 专项**运行（2026-11-16 用户批准，
  ADR-082：移出 push 路径；仅作平台证据、不阻断 CI）；**NetBSD/OpenBSD/
  DragonFly 仅支持 SSH 远程开发**（作为被 Windows/FreeBSD 内置 SSH 客户端连入的目标，
  不要求原生工具链/引擎——ADR-013 修订 2026-11-03 用户指令，DragonFly 同日追加同待遇）；
  三者代码与文档保留，不作验收结论；
- 不使用任何 GNU 工具链；Rust 锁定 1.101.0（`rust-toolchain.toml`，2026-12-26 用户指令升至最新，ADR-069 追加修订），MSRV 声明为 1.101；
- **数据库工具链与 Rust 内存安全（2026-11-30 用户指令，任务书 v3.1 TB-01—TB-05）**：
  DuckDB 引擎与 CLI 已锁 2.0.1、crate `=1.20001.0`（2026-11-30 实施，见
  `specs/001-whcode-harness/source-whcode-taskbook-v3-rev-2026-11-30.md`）；数据库工具链
  只允许 DuckDB CLI 与 Rust，Python 数据库工具已淘汰；SQL 外部输入必须参数绑定；
  自有 Rust 代码一律禁止 `unsafe`（含 build.rs、测试与示例），唯一例外按 ADR-015；
- **ZCode 4.2.0 对齐与全仓工具链（2026-11-30 用户指令，任务书 v4／v6；ADR-105—107、ADR-123）**：
  功能与 UI 以 ZCode `4.2.0`（commit `82a618d4`）为 1:1 对齐基线，按四态矩阵逐面登记，
  不允许未登记差距；“无法对齐的按功能在原有基础上新增”，与铁律冲突的登记“有意差异”；
  工具链一律 Rust，仓库内不得有被执行的 Python（迁移期按
  `docs/guides/rust-toolchain-policy.md` 登记缺口）；能并发的并发、能多线程的多线程，
  但受 NFR-211／216 与全局有界执行器约束；
- 许可证 BSD-2-Clause，版权主体 FreeBSD 中文社区；
- **GUI 必须原生**：禁止以内嵌浏览器引擎（WebView／WebView2、CEF、Tauri／wry、Electron、
  NW.js 等）作为桌面界面外壳；Web UI 只作独立浏览器前端（FR-603），不得充当桌面 GUI
  （ADR-026 铁律级）。GUI 需求见 FR-711—FR-715（只读 v1），选型与资源预算见 ADR-027。

### 1.1 项目优先序（2026-10-21）

1. **资源占用**：内存、GPU、线程、句柄四类同时优化；新增固定占用必须有 ADR，空闲态不得随会话数线性增长。
2. **安全优先**：默认回环监听、追踪 `redacted`、最小权限、凭据不落日志与事件；放宽必须用户批准 + ADR。
3. **BSD 兼容**：保持代码级兼容与交叉检查；不改变 ADR-013 的验收范围，BSD 仍延后。
4. **禁用 GNU 工具（铁律）**：ADR-141 把“尽量使用 LLVM 原生”从口径升级为铁律——Windows 构建链只用
   LLVM 系列（rustc gnullvm ＋ llvm-mingw 的 clang／lld／llvm-ar），淘汰 MSVC 工具链通道（`.cargo/config.toml`
   不设 msvc 目标段、CI 不装不引 msvc 工具链名、ARM64 改 aarch64-gnullvm 宿主原生），不引入 GCC／binutils 或 GNU
   工具链依赖；例外仅为 DuckDB 的 MSVC C ABI 载荷与 BSD 证据通道的系统包编译器，均由
   `whcode-xtask toolchain-llvm-only` 判定；
5. **内存安全**：普通 Rust 零 `unsafe`；禁止 `mem::forget`；队列/缓冲/缓存必须有界；句柄 RAII 并有释放测试；汇编仅按 ADR-015 例外（NFR-215）。
6. **性能与并发**：内存/CPU 优化先测量；多线程禁止原型先行；设计前研读一手文献并提交并发档案；汇编仅按 ADR-015 例外（NFR-216/217）。
7. **并发优先（2026-11-30）**：相互独立、无数据依赖、无顺序要求的工作默认并行；CPU 用固定有界线程池（默认 `min(可用核数, 8)`），I/O 并发上限显式；禁止无界 `spawn`、每会话常驻线程与无界队列；并行批次有取消、超时、错误传播与顺序重排；不达标即回退（ADR-106／NFR-223）。

### 1.2 核心哲学（2026-10-21，2026-10-29 增补知难行易）

1. **形式主义**：任何代码、接口、文档、流程、UI 都是形式；先问它解决什么真实矛盾，答不出不做。
2. **正负和解**：任何功能都有代价；提案必须写正面、负面、承担者与和解理由。
3. **三重时间**：设计必须有过去来源、现在证据、将来失效条件与复审触发。
4. **物质—意识**：文档必须落到代码/测试/产物，产物必须被文档解释；不一致以可复现事实为准。
5. **没有最佳实践**：现行硬约束是当前和解，不是永恒真理；变更走 ADR 并写复审条件。
6. **0 信任**：不信任报错、文档、外部事实与自己的旧结论；按风险独立复核。
7. **知难行易（任务认知先于手段）**：先弄清任务方向、目标与用户真实意图，手段（工具/框架/路径）是次要且可替换的变量；方向不明必须提问，不得先开工（`docs/guides/knowing-before-doing.md`，宪法原则 X）。开工前相关标准化文献（ISO／IEEE／国标／官方文档／规范／建议）的启发式研读并落盘是其知识面体现（`docs/guides/software-engineering-process.md` §1.6）。

### 1.3 自由、主体性与安全（2026-10-21）

1. **自由不被定义**：不替用户定义善/道德/自由；默认值可见、可改、可撤销，不做“为你好”的强制。
2. **退出权**：用户可随时停止使用并带走全部数据；禁止私有格式锁定、隐藏导出、强制账户/联网、暗黑模式。
3. **山洞**：任何仪表盘/模型都是局部视角；未知与盲区显式标 `unknown`/`[待验证]`，不制造全知幻觉。
4. **证明优先**：测试/测量/复现命令优先；不用宏大叙事替代证据，不以“改造用户工作流”为目标。
5. **主体性**：不做排行榜、连胜、羞耻驱动与行为操纵；工具增强判断，不替代判断。
6. **安全反教条**：安全措施必须有威胁模型、证据、代价与失效条件；不以“最佳实践/合规”结项；默认拒绝等现行措施是当前和解。

### 1.4 一刻哲学工程推论（2026-10-21）

1. **不伪造**：工具、模型与代理不得编造结果、文件内容或外部事实；未知标 `unknown`/`[待验证]`。
2. **反进步叙事**：采用率、星数、下载量、主流共识不是正确性证据。
3. **反苦难**：不以 RTFM、加班、牺牲作为设计或贡献证据；错误信息可操作、不责怪用户。
4. **自反文档**：写明假设、适用范围与复审日期；知识会过时。
5. **和解优先**：评审以可执行共识为目标，不把技术分歧道德化。
6. **去神圣化**：记录具体工作与取舍，不写天才/大佬神话。

详见 `docs/guides/yike-philosophy.md`。

**冲突判定**：以可复现证据为准；涉及用户自由与安全底线时，不得以“效率/主流/最佳实践”为由放宽；
任何一条规则都不得被用来伪造证据、压制反对意见或拒绝必要工作（`docs/guides/philosophy.md` §9）。

## 2. 开工前必读（按顺序）

**任务书基线**：v3 原文＋2026-11-30 修订书
（`specs/001-whcode-harness/source-whcode-taskbook-v3-rev-2026-11-30.md`，TB-01—TB-05）；
两者冲突时，就修订书 TB 条目覆盖的范围以修订书为准，其余以 v3 原文为准。

**先读公理**：`specs/001-whcode-harness/coherence/axioms.toml` 与
`docs/guides/axiom-system.md` 是最高层（ADR-086）；下表其余条目是本文件维护的阅读目录，
按任务域取用，不构成对公理的替代。

| 顺序 | 文件 | 读它是为了 |
|---|---|---|
| 0 | `docs/guides/philosophy.md` | 最高层方法论：形式主义、正负和解、三重时间、0 信任 |
| 1 | `specs/001-whcode-harness/spec.md` | 需求基线：FR/NFR、验收场景、Assumptions |
| 2 | `specs/001-whcode-harness/plan.md` | 架构、技术选型、阶段划分 |
| 3 | `specs/001-whcode-harness/data-model.md` | 表结构、状态机、事件 schema |
| 4 | `specs/001-whcode-harness/contracts/` | 八份接口契约（CUI／App 服务／事件／SDD 产物等） |
| 5 | `specs/001-whcode-harness/tasks.md` | 任务编号、依赖、完成状态（权威进度） |
| 6 | `specs/001-whcode-harness/checklist.md` | 验收检查点：改了什么就要能对上哪个 Check |
| 7 | `docs/guides/repository-layout.md` | 目录分类与根文件白名单（由测试强制） |
| 8 | `docs/guides/software-engineering-process.md` | G0—G5 门禁、角色合并、产物映射 |
| 9 | `docs/guides/design-principles.md`、`module-design.md` | 设计原则与 17 个 crate 的职责边界 |
| 10 | `docs/guides/ui-design.md`、`gui-suspend.md` | 主题色值、墨水屏/AMOLED、i18n/RTL、挂起规则 |
| 11 | `docs/adr/`、`docs/matrices/` | 已批准决策与平台/能力矩阵（先看，勿重复决策） |
| 12 | `docs/guides/test-model-sensenova.md` | 测试模型接入、图像输入、已知限制与实测记录 |
| 13 | `docs/guides/performance-and-concurrency.md`、`docs/adr/ADR-015-design-first-concurrency-and-assembly.md` | 并发档案、文献门槛、汇编例外 |
| 14 | `docs/guides/yike-philosophy.md` | 一刻哲学源流、二十九章命题与工程翻译 |
| 15 | `engineering-doctrine/README.md` | 可移植工程哲学与开发准则（供其他项目复制） |
| 16 | `docs/guides/signal-chain-completeness.md` | 信号链完备原则（T116 复盘：交付 = 信号存在，而非执行存在） |
| 17 | `docs/guides/knowing-before-doing.md` | 开工前任务认知卡：方向、目标、用户意图、判据、非目标；手段后置 |
| 18 | `docs/guides/standards-baseline.md` | 标准基线单一事实源：引用哪个标准、什么版本、作何判定、停用对象登记；引用标准先看这里 |
| 19 | `docs/guides/coherence-audit.md` | 融洽性审计：Γ 规则体系与 M 仓库模型的满足关系、可判定片段、三阶段计算与反例台账 |
| 20 | `docs/guides/axiom-system.md` | 公理体系与充分性审计：45 条公理、判定程序索引、待办充分性判据；编号与本文件及 `coherence-audit.md` 的 `COH-` 条目分开引用 |
| 21 | `docs/guides/zcode4-alignment.md` | ZCode 4.2.0 功能与 UI 全量对齐：四态矩阵、净室流程、有意差异与验收判据 |
| 22 | `docs/guides/rust-toolchain-policy.md` | 全仓 Rust-only 工具链：Python 禁令、迁移批次、等价性与防复活门禁 |

## 3. 环境与常用命令

Windows 下若 `cargo` 不在 PATH：

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
```

标准验证链（提交前至少跑前五项；涉及布局/CI 时全跑）：

```powershell
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- setup-windows-llvm   # Windows 首次前置：装 llvm-mingw（固定版本＋SHA256）与 rustup gnullvm 工具链（ADR-073）；`--print-env` 打印需导出的 PATH／RUSTUP_TOOLCHAIN；默认缓存目录 `local/toolcache`（`--cache-dir`／`WHCODE_TOOLCACHE` 优先，ADR-147）
cargo run --locked --quiet -p whcode-dev -- fetch-duckdb     # 首次构建前置：Rust 工具拉取并校验 DuckDB（不链接 DuckDB；交叉／ARM64 载荷：--target aarch64-pc-windows-gnullvm，工具自动映射到 msvc 载荷，ADR-043／ADR-141；构建目标为 gnullvm，载荷仍取 msvc 包）
cargo build --locked --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --locked --workspace -- --skip extreme_scale
cargo test -p whcode-tests --test layering       # 分层/平台分支/前端不触库
cargo test -p whcode-tests --test layout         # 目录分类门禁
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- clean --scope all      # 构建物/缓存清理 dry-run（--apply --record 执行；支持 --json／--cache-dir／--policy-file／--max-age-days／--ignore-active 与 toolchain scope，§7.2）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability   # FR↔任务↔Check 三方追溯（含缺口登记合规）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts         # 任务/Check/FR 计数声明与实际一致
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts --spec 004        # 004 独立账本（ZCode 4.2.0 全量对齐）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability --spec 004  # 004 独立账本三方追溯
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- knowing-first  # 知难行易落点门禁（宪法原则 X）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase pre   # 融洽性 pre 门禁（ADR-085：M ⊨ γ 可判定片段；反例即阻断）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase pre --spec 004   # 004 独立账本 pre 门禁
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase mid --independent   # 批次提交前：反向路径对账（记录型）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase end --strict        # 收口：未登记反例即红
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- package-windows --verify --record artifacts/install-verify-windows-amd64.txt  # 发布包安装验证（交付相关改动必跑；--target aarch64-pc-windows-gnullvm 只打包，ARM64 安装验证由 CI 原生 runner 执行，ADR-074）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- eol                   # LF + 无 BOM 审计
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- docs-style            # 文档文风验收（禁用词/表情符号/直引号/套话）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- i18n-po --check       # i18n PO 源文件与内建目录同步
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- workflows             # CI workflow 语义门禁（与 CI 同源）
cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask -- measure-resources --test session_switch   # 资源铁律 M1/C4：测试进程 RSS/CPU 达标（ADR-121）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- frontend-budget    # 前端预算审计（涉及前端时；FR-618）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- adr-limits            # 新 ADR 已知限制/失效条件门禁（FR-763；新增 ADR 必跑）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coverage             # 覆盖率试点（FR-762；app/store 行覆盖 ≥90%，CI 非阻断）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- arch-check           # 架构约束：依赖/行数/公开函数上限/模块分层/豁免对账（REC-004）
cargo run -p whcode-dev --bin whcode-xtask -- smoke-sensenova          # 真 API 冒烟（FR-764；无凭据自跳过，不记通过）
# Rust-only 门禁（T457／FR-828；先与旧 Python 同源对照，CI 切换待全部迁移完成）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- eol
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- docs-style
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coverage
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- i18n-po --check
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- arch-check
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- check-actions
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- check-release --dir target/dist --write   # 发布包 tag／版本／SHA256 四方一致（T457 迁移自 check-release.py）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- code-scanning
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- adr-limits
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- knowing-first
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- standards-baseline
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- workflows
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- cache report [--json]
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- cache prune [--apply]
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- clean --scope toolchain [--apply] [--record]
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- build-info [--json]
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- python-inventory   # Python 迁移台账：新增脚本即失败
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- toolchain-no-python   # CI 工作流 Python 执行路径防复活
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- toolchain-llvm-only   # Windows 构建链 LLVM 原生铁律（ADR-141；禁 GNU 与 msvc 工具链通道）
cargo audit                                                                # 依赖 advisory 扫描（全 lockfile；权威扫描器；CI supply-chain 已执行）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- frontend-budget [--selftest]   # 前端 JS／CSS／DOM 预算与禁用面（FR-618）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- tui-smoke [--exe <路径>] [--json <路径>]   # TUI 三项可自动化冒烟（V-003，人工四项显式登记）
cargo run --locked --quiet --features web-smoke -p whcode-dev --bin whcode-xtask -- web-smoke [--exe <路径>] [--json <路径>]   # 回环 TLS 三项冒烟（FR-603／ADR-116；特性默认关闭）
cargo run --locked --quiet --features web-cdp -p whcode-dev --bin whcode-xtask -- web-a11y-check [--exe <路径>] [--out <目录>] [--chrome <路径>]   # tablist 键盘／RTL／焦点／ARIA 真浏览器验收（Check 294；chromiumoxide）
cargo run --locked --quiet --features web-cdp -p whcode-dev --bin whcode-xtask -- web-mobile-check [--exe <路径>] [--out <目录>] [--chrome <路径>]   # 三视口布局与 ≥44px 命中区（FR-618；决策 10）
cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- e2e-scenarios [--list|--run] [--scenario <名称或目标>]   # 六类 E2E 场景清单校验与运行（REC-005）
```

**测试验收入口唯一（ADR-037）**：测试“通过”结论以 GitHub Actions 日志与 artifact 为准；
本地运行只作复现与排障。CI 未实际运行时（无远端仓库）必须登记缺口，不得以本地全绿冒充。

运行入口：

```powershell
cargo run -p whcode-bin --release -- doctor
cargo run -p whcode-bin --release -- doctor --json
cargo run -p whcode-bin --release -- bench baseline --out artifacts/baseline.json
cargo run -p whcode-bin --release --             # Windows 默认 GUI；--tui 终端界面（按 q 退出），--cli 命令行
```

### 3.1 测试模型与图像输入（SenseNova 6.8 Flash Lite）

- 端点 `https://token.sensenova.cn/v1/chat/completions`，模型 ID
  `sensenova-6.8-flash-lite`；凭据只存本地 `local/sensenova.env`，不入库、不进日志与事件。
- 图像输入：`messages[].content` 使用内容块数组，图片经 `image_url` 传入；`image_url`
  可用对象 `{"url": ...}` 或字符串。URL 可为公网地址或
  `data:image/{png|jpeg|webp};base64,...` Data URL；支持 JPG/JPEG/PNG/WebP。
- 已实测拒绝的形态：`type: "image_base64"` 返回 400 `invalid content`，不要使用。
- 函数调用（2026-10-29 实测）：原生支持 OpenAI 兼容 `tools`/`tool_choice`/`tool_call_id`
  流程，工具结果以 `role: "tool"` 回传，`function.arguments` 为可解析 JSON 字符串；
  P0-2 工具系统无需 JSON 协议模拟。
- 思考参数：`thinking` 必须是对象 `{"type": "enabled"}`（字符串会 400 `invalid arguments`）；
  `reasoning_effort` 取 `low`/`medium`/`high`/`max`/`none`，项目测试用 `max`。
- 上限：上下文 256K（用户提供，官方未单列，标 `[待验证]`）、`max_tokens` 上限 65536；
  图片张数与总大小官方未对 6.8 单列，
  保持 `[待验证]`，以接口错误响应为准。
- 图像测试约定：小图（建议 ≤ 1 MB）优先 Base64；记录图像数量、字节数、用量与耗时；
  追踪保持 `redacted`，图片内容不得进入日志或事件正文。
- 完整参数、实测记录与官方来源见 `docs/guides/test-model-sensenova.md`。

## 4. 架构与依赖纪律（由 `test_layering` 强制）

单向依赖，禁止反向与跨层捷径：

```text
whcode-domain  ← 叶子：状态/事件/错误/门禁/审计/追踪；零内部依赖
whcode-platform ← 唯一允许 cfg(target_os) / CARGO_CFG_* 的 crate
whcode-app     ← 命令编排/权限/快照；禁止依赖前端；SQL 只在 store（ADR-018）
whcode-store   ← 唯一 DuckDB 链接点与写者服务
whcode-llm / whcode-speckit / whcode-tools / whcode-runtime / whcode-mcp / whcode-lsp ← 领域服务
whcode-tui / whcode-cui / whcode-web / whcode-ssh / whcode-gui ← 前端适配器：依赖 whcode-app 与 whcode-domain；
                                    不自行打开数据库（web／ssh 只透传装配根注入的 `Connection` 类型，ADR-018/030）
whcode-bin     ← 装配根：配置、日志、feature 组装
whcode-dev     ← 构建前置：DuckDB 载荷下载/校验/解包；不链接 DuckDB、不依赖内部 crate
```

- 平台差异只能出现在 `whcode-platform`；其他 crate 出现 `cfg(target_os)` 即门禁失败。
- 前端不得直接打开数据库、不得绕过应用服务；`whcode-web`／`whcode-ssh` 只能把装配根注入的
  连接透传给 `whcode-app` 命令（SQL 仍只在 store，ADR-018）；新增能力先落在 `whcode-app`。
- 新增 crate、依赖或跨层调用必须先有 ADR，再改 `Cargo.toml` 与门禁白名单。

### 4.1 Rust 内存安全与资源纪律（NFR-215，2026-11-30 升为全局编程要求）

以下为当前强制基线（可复审的和解），不是普适最佳实践。该要求适用于本仓库全部后续
批次，包括 build.rs、测试、示例与 CI 辅助代码；不以任务类型为由豁免：

- 自有 crate 的普通 Rust 禁止 `unsafe`：`workspace.lints.rust.unsafe_code = "forbid"`；契约测试
  `crates_forbid_unsafe_code_via_workspace_lints` 校验 17 个成员与 `tests` 全部继承。
  `forbid` 不可被 `#[allow]` 覆盖；`build.rs` 与测试代码同样受约束。汇编例外仅按 ADR-015
  执行：独立 crate/模块、安全包装、跨平台回退与差分测试，不得在现有 crate 内开洞。
- clippy 默认组（`all`）零告警；CI 以 `-D warnings` 强制，禁止用 `#[allow]` 静默绕过
  与安全相关的告警。
- 禁止 `mem::forget`（clippy `mem_forget = "deny"`）；不得用 `Box::leak` 规避生命周期。
- 队列、缓冲、缓存、事件通道必须有容量上限与上限测试；禁止无界累积；每个会话不得新增
  常驻线程。
- 文件、套接字、线程、事件句柄一律 RAII；实现 `Drop` 或显式关闭，并有释放测试。
- 内存上限与泄漏回归：`memory_limit` 只约束 DuckDB 缓冲管理器，不代表进程 RSS；RSS 按 NFR-201—204、线程/句柄按 NFR-211 测量，长时斜率归 5.5 小时稳定性长跑（ADR-033）。
- 并发优先（2026-11-30，ADR-106／NFR-223）：独立工作默认并行；CPU 用固定有界线程池（默认 `min(可用核数, 8)`），I/O 并发上限显式；禁止无界 `spawn`、每会话常驻线程与无界队列；并行批次有取消、超时、错误传播与顺序重排；新增或重写的并发面按 NFR-216 交档案、按 NFR-217 测量，不达标即回退。
- 工具链语言边界（2026-11-30，ADR-107／NFR-225）：构建、测试、门禁、诊断、清理、打包、发布与审计工具一律 Rust；仓库内不得有被执行的 Python；迁移期缺口按 `docs/guides/rust-toolchain-policy.md` 登记。
- 构建体积与缓存（2026-12-01，ADR-109／NFR-226）：dev 用 `line-tables-only`、release 去符号；release 主程序 ≤ 40 MiB；每个检出只用仓库根 `target/`；CI 缓存键含 rustc／三元组／`Cargo.lock`／feature；`target/` > 60 GiB、TEMP `whcode-*` > 200、任务收口或发布前必须清理；`whcode-xtask cache report/prune` 为 Rust 入口，清理默认 dry-run、显式 `--apply` 并留证据。
- 第三方依赖内部的 `unsafe` 不作零承诺：以版本锁定、依赖记录与最小特性控制风险。


### 4.2 证据层级与三次复查（00a §7）

1. **证据层级**：代码、commit、测试与遥测 > 邮件/issue > 官方文档 > 复盘/博客 > 二手/AI。
2. **AI 总结不得作为唯一证据**；关键结论必须回到一手来源。
3. **三次复查**：查证（回到一手）→ 交叉验证（至少两个独立来源）→ 判定
   （确证/存疑/无法核验）。
4. 无法核验时标 `[待验证]` 或 `[存疑]`，不得默认为确证。
5. **可逆性分级**：可逆决策允许快速验证；不可逆决策（数据格式、协议、权限、
   并发内存序）必须设计先行并留回退证据。

## 5. 工程过程门禁（摘要）

| 门禁 | 本仓库落点 | 不可省略的证据 |
|---|---|---|
| G0 范围 | `spec.md` 范围/Assumptions、ADR | 范围外事项明确列出；开工前标准文献研读记录可定位（`software-engineering-process.md` §1.6） |
| G1 需求 | FR/NFR、`tasks.md`、`checklist.md` | FR ↔ 任务 ↔ Check 三方追溯 |
| G2 设计 | `plan.md`、`data-model.md`、`contracts/`、设计指南 | 关键决策有 ADR；可映射到 crate |
| G3 实现 | `crates/**`、`tests/**` | fmt/clippy/test 全绿；正向与失败路径测试 |
| G4 验收 | `artifacts/`、Check 勾选 | 实测证据；未取得者标注缺口 |
| G5 发布 | `CHANGELOG.md`、git tag、README | 标签指向可复现提交 |

- **禁止跨门禁跳跃**：先写实现再补需求、用交叉编译冒充运行验证、用未复现的断言改基线，
  都属于已发生过的反面案例，不得重演。
- 门禁判定必须由程序实施（测试/脚本），不得以提示词或人工口头结论代替。
- 无法取得证据时写“未取得/阻塞”，不得勾选通过，不得伪造日志。

### 5.1 CI action 版本铁律（2026-10-24）

- 工作流 `uses:` 必须同时满足：**最新 release 版本** + **固定 commit SHA**，写法为
  `owner/repo@<40 位十六进制 SHA> # vX.Y.Z`；禁止 `@main`、`@master`、`@vN` 等可移动引用。
- `.github/scripts/action-versions.json` 是唯一事实源（版本 + SHA + 复核日期）；
  `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- check-actions` 在每次 CI 离线校验
  （T457 迁移自 `check-actions.py`），`platform-verification-scheduled.yml` 的 `action-audit` job 每周
  （schedule）用 `check-actions --online` 联网复核上游最新版本。
- 升级流程：`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- check-actions --update`
  刷新清单 → 同步工作流引用与版本注释 → 离线门禁通过 → 提交。例外必须走 ADR，
  不得以“临时”为名跳过。
- Dependabot 的 `github-actions` PR 只负责提议：合并前必须运行 `--update` 并提交清单，
  否则离线门禁失败；不得以自动升级为由绕过最新版本 + 固定 SHA 的要求。

### 5.2 Code Scanning 零告警铁律（2026-10-28，用户指令）

- `security/code-scanning` 必须**时刻保持 0 条 open 告警**。
  推送后必须运行 `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- code-scanning`
  复核（Rust 入口；Python 版仅在迁移对照期保留）；`platform-verification-scheduled.yml` 的
  `code-scanning` job 在每周 schedule 与手动触发时复核。查询被阻塞（无凭据/无网络/无
  分析）时写“阻塞”并停下，不得跳过、不得以本地推断冒充通过（ADR-037）。
- **分析配置（2026-11-28 用户指令，advanced setup）**：Code Scanning 由仓库自管工作流
  `.github/workflows/codeql.yml`（`github/codeql-action` init/analyze，版本与 SHA 受 §5.1
  门禁约束），不再使用 GitHub 托管的 default setup（已 API 关闭）。语言 `rust`＋
  `javascript`＋`actions`，其中 `rust` 为**必选语言**（任务书 v3.1 TB-04；移除或替换
  须用户批准与 ADR 修订）；`build-mode: none`，查询集 `security-extended`（对齐原 default setup 的
  `query_suite=extended`）；**威胁模型为 advanced setup 默认的 `remote`**——原 default setup
  配置为 `remote_and_local`，收窄经用户批准：`temp_dir`/`current_dir`/`env::var(_os)`/
  `fs::read` 等本地源不再作为污染源，2026-11-28 的 683 条存量告警（path 656／log 11／
  cmd 6／deser 10）的 source 全部属本地模型，该类别因此不再产生；**不得**据此把“分析范围收窄”表述为“已修复”。本地源类别的真实收口仍按代码
  修复推进（`..` 清洗、canonicalize＋前缀检查、bool 化、大小上限），与告警压力解耦。
  `threat-model` 如需改回 `remote,local` 必须用户批准并在本文件登记。
- 告警只能由**修复代码 + CodeQL 重新分析**消除；禁止用 dismiss／关闭告警代替修复，
  AI 不得以“误报”为由批量关闭。确属模型误判时，必须先写威胁模型与证据再申请，
  且以代码级收口（bool 化、脱敏取值、非敏感命名）落地，不做静默压制。
- 日志、事件、错误消息与**测试断言消息/panic 文案**一律不得插值凭据、会话标识或
  证书材料派生值。CodeQL 的敏感来源是**命名启发式**：`secret`、`session_id`/
  `session_key`、`user_id`、`cert` 词根、`api_key`/`api_token`/`oauth`/`auth_key`、
  `password` 等；`bool` 与整型计数**不是**屏障（`.len()` 之和同样携带污染）。
  因此断言消息只写静态文案或常量（如 `{name}`、`{DEFAULT_LIMIT}`），需要诊断值时
  先降为 bool 再断言；函数名含 `redact`/`hash`/`crypt`/`encode` 不在敏感词表内。
- 新增 `println!`/`eprintln!`/日志宏输出前，必须确认该值不沿“持有凭据的对象”传播：
  dyn 派发的方法，其结果会继承接收者的污染；**`?`（TryExpr）本身也是污染通道**——对被检
  `Result` 内容（含 `Ok` 里的密钥值）做 `?`，会使该函数的返回 `Result` 被判为密钥派生值。
  因此**已求值的密钥值不得驻留长期对象**（`HttpClient` 按请求求值、即用即弃），不得跨装配
  边界传参，也不要用 `secret_result?` 直接传播：装配期判定收口为 `map(|_| ())`，请求期用
  显式 `match` 让注入项只存活于本帧（见 `HttpClient::with_tls`／`open_stream` 的 `#[expect]` 说明）。
- 装配期需要在“不接触密钥”的前提下校验剖面（如鉴权头重复）：用
  `AuthScheme::declared_header_names()`／`declared_query_names()` 这类**声明名**，不要先
  `inject()` 再比较——求值结果一旦进入返回值作用域，整条输出链都会被判为密钥派生。
- 新增或修改测试后，必须在本机复跑 `cargo run -p whcode-dev --bin whcode-xtask -- code-scanning`；
  有 open 告警必须修完再推送，不得“先推再修”。

## 6. UI 与资源纪律

- 前端**能多简陋就多简陋**：无框架、无打包器、服务端直出 + 原生 ESM（ADR-014）。
- 预算：首屏 JS ≤ 50 KB（gzip）、CSS ≤ 20 KB（gzip）、DOM ≤ 2000 节点；无 WebGL/视频/自动播放/第三方字体。
- 主题精确色值：`amoled-night` 背景 `#000000` 前景 `#E6E6E6`；`eink-day` 背景 `#FFFFFF`
  前景 `#000000`；`eink-night` 背景 `#000000` 前景 `#FFFFFF`；GUI 另有 `terminal-green`
  背景 `#000000` 前景 `#00FF00`（2026-10-24 用户新增，OLED 兼容纯黑）；2026-11-06 用户新增并批准冻结（原 zcode 系，2026-11-17 用户指令
  更名 whcode 系，色值不变；ADR-057/FR-739）：`whcode-day` 背景 `#f8f8f8` 前景 `#262626`、
  `whcode-night` 背景 `#161616` 前景 `#d4d4d4`（完整 token 单一事实源
  `whcode_domain::theme_tokens`，Web CSS 为受校验产物）。默认主题为 `whcode-night`
  （2026-11-06 用户批准切换，2026-11-17 随主题更名）；**既有四套铁律色值一个不动**，墨水屏避免大面积中间灰
  与渐变，中间灰判据按真灰口径（R=G=B）。TUI/GUI/Web 六套齐备。
- 减少无效动效；能交给 GPU 的交给 GPU，不能的关闭；不得为每个会话增加固定资源占用。
- 窗口最小化/不可见时停止绘制与动画：恢复去抖 ≥250 ms，单次全量重绘，事件游标连续（FR-617）。
- i18n：十六套语言目录必须同时可用（`zh-CN`／`zh-TW`／`en`／`ja`／`ko`／`ru`／`fr`／`es`／
  `de`／`ar`／`hi`／`ur`／`bn`／`pt-BR`／`id-ID`／`tr-TR`，2026-11-08 用户指令，后续追加），全部随二进制内嵌；新增或修改文案必须
  在同一次提交里改齐全部目录，否则 `all_catalogs_define_the_same_keys` 失败；
  `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- i18n-po` 同步 PO 源文件（`crates/whcode-domain/src/i18n/po/<locale>.po`），
  `--check` 为漂移门禁；阿拉伯语与乌尔都语为 RTL，文档语言与方向已由 Web 注入，
  镜像布局的未实现部分在 `docs/guides/ui-design.md` 登记，不得以 `dir="rtl"` 冒充已完成镜像。
- **原生 GUI 铁律**（ADR-026）：桌面界面必须原生渲染或原生控件；禁止任何内嵌浏览器引擎的
  壳层（WebView／WebView2、CEF、Tauri／wry、Electron、NW.js）。GUI 需求已立（FR-711—FR-715，
  只读 v1），选型与预算见 ADR-027（iced + `tiny-skia` 软件光栅，默认不建 GPU 上下文）：
  空闲 1200×800 下 RSS ≤ 96 MB、线程 ≤ 24、句柄 ≤ 256、CPU ≤ 0.2% 单核，六套主题精确色值
  （`amoled-night`／`eink-day`／`eink-night`／`terminal-green`／`whcode-day`／`whcode-night`，见 FR-713 与 ADR-027 修订记录）。

## 7. 编码与文档规范

- 源码标识符、类型名、命令名用英文；文档正文用中文；中英混排按上下文判断，不硬拆术语。
- 文风（2026-11-08 用户指令，由 `whcode-xtask docs-style` 判定）：禁用词表
  （当前含表示“平台流水线”的黑话词，一律改说“通道”；完整词表见 `whcode-xtask` 的 `BANNED_WORDS`）；文档禁表情符号与勾叉符号；中文正文引号用“”或‘’；
  禁套话与欧化句式（清单见 `whcode-xtask` 的 `AI_CLICHES`）。翻译稿须地道、准确、去 AI 味，
  交付前经三审三校（术语一致、语句自然、与原意等值）。
- 中文正文（含注释）引号用“”或‘’，不用英文直引号；禁止使用“”‘’。
- 所有文本文件 **UTF-8 无 BOM**，换行 **LF**（`.gitattributes` + `.editorconfig` + rustfmt 三重保证）。
- 不得篡改代码块与非注释代码；注释只在逻辑不自明处添加。
- 未实现事项必须显式标记（`未实现`/`阻塞`），写清当前行为，不得依赖隐含默认值。
- 临时脚本、探测脚本、运行日志一律放 `local/`；**不入库**；临时脚本与运行日志
  由 `whcode-xtask clean --scope script` 回收（长期验证工具与凭据在脚本内 `KEEP_ALWAYS` 显式保留）。
- 新增根文件必须同步 `tests/contract/test_layout.rs` 白名单与 `repository-layout.md`；
  根目录不接受源码、脚本或散文档。

### 7.1 存储类型规则（ADR-036，schema v7 引入，当前 v53）

- **JSON 语义列一律 `VARIANT`**：`events.payload_json`、`tasks.acceptance_json`、
  `stage_artifacts.refs_json`、`session_overview.by_stage_json`、`checkpoints.delta_json`、
  `checkpoints.artifact_refs_json`、`audit.detail_json`；新增 JSON 列同此口径。
- **任意文本列保持 `TEXT`**：`stage_artifacts.content`、原型表 `m0_events.payload_json`
  及不保证 JSON 的列，不得转 `VARIANT`。
- **转换口径唯一**：写入 `CAST(? AS JSON)::VARIANT`（禁止 `CAST(? AS VARIANT)`）；
  读取/导出/展示 `CAST(CAST(col AS JSON) AS VARCHAR)`；旧文本列的上限与合法性校验
  必须在文本层保留，不得因类型变化失效。

### 7.2 临时构建物与缓存清理（2026-11-10 用户指令）

- **清理对象**：仓库根 `target/` 与 `git worktree list` 登记的每个工作树的 `target/`（子项级扫描，
  正在运行的可执行文件计入受保护跳过）；系统 TEMP 下 `whcode-*`／`wt-probe-*` 残留（目录与文件）；
  仓库内 `*.tmp`／`*.bak`／`*.orig`／`*.rej`／`*~`／`*.log` 与根 `whcode.duckdb*`；`local/` 一次性
  脚本与运行日志；仓库内 `__pycache__/` 与 `*.pyc`；`local/` 下载缓存与旧发布目录
  （`duckdb-cli-*`、`release-*`、`build-release-*`、`ci-*`、`audit*` 与压缩包）；工具链缓存
  （`local/toolcache`、`local/toolchain`、TEMP `whcode-toolcache`）中**非当前锁定版本**的
  llvm-mingw 目录与归档（`--scope toolchain`；当前锁定版本永不进入删除集，ADR-147）。
- **触发条件**（任一满足即执行）：`target/` 合计超过 60 GiB；TEMP 下 `whcode-*` 残留超过 200 个；
  任务收口或发布打包前；连续两次构建出现无法解释的增量差异。
- **执行方式**：`whcode-xtask clean --scope all` 只报告；`--apply --record` 执行并落
  `artifacts/clean-run-*.json`。活跃构建保护只认正在编译的 `rustc.exe`／`rustdoc.exe`／
  `cargo-clippy.exe`／`clippy-driver.exe`（`cargo run` 的父 `cargo.exe` 不构成拒绝；确认无编译
  依赖时可用 `--ignore-active` 显式豁免）；最近 30 分钟修改过的对象按活跃保护跳过，可用
  `--max-age-days <天数>` 调整；输出按实际 scope 动态分组（`--verbose` 列全部对象，`--json`
  输出结构化结果）；`--cache-dir` 覆盖工具链缓存根，`--policy-file` 以行式规则
  （`keep`／`delete-local`／`delete-download`／`temp-prefix`）扩展保留与删除模式。
- **测试临时目录**：测试统一使用 `whcode_platform::testing::TempDir`（`test-support` 特性，默认
  关闭、零新增外部依赖）在作用域结束（含 panic 展开）自动回收，命名以 `whcode-` 开头供 `temp`
  scope 兜底；禁止新增无守卫的手写临时目录夹具。
- **永久豁免**：`local/` 的凭据（`sensenova.env`）、长期验证工具与考据数据（`KEEP_ALWAYS`）、
  外部参考源码克隆（`dsh-src`、`zcode-src` 等，研究证据以路径＋commit 指向）、`vendor/`
  （构建依赖，重新取得需联网）、`artifacts/` 证据。
- **证据口径**：只有 `--record` 落盘的清单、释放量与失败／阻塞项算清理证据。0 字节对象被系统
  ACL 拒绝时登记“阻塞”并注明原因，不反复重试，也不得以“已清理”表述。

## 8. 禁止事项

- 禁止 `cargo fmt` 之外的自动重排大面积无关代码；禁止顺手重构与本次任务无关的文件。
- 禁止跳过测试、删除失败测试、用 `#[ignore]` 藏起失败；实验性用例须显式说明运行方式。
- 禁止在日志、事件、测试夹具、提交内容中写入真实 API Key 或其他凭据。
- 禁止修改全局 git 配置；本机无签名密钥时用 `git commit --no-gpg-sign`，不得改配置绕过。
- 禁止把交叉编译通过、静态推断、单次样本当作平台或性能结论。
- 禁止在 CI 工作流中使用可移动 action 引用（tag／分支）或非最新版本；升级必须同步
  `.github/scripts/action-versions.json` 与工作流 SHA（§5.1）。
- 禁止在未获用户批准时扩大平台范围、引入 GNU 工具链、增加 32 位目标或替换核心依赖。
- 禁止浏览器套壳式桌面 GUI（WebView／WebView2、CEF、Tauri／wry、Electron、NW.js 等，
  含“自绘窗口 + 内嵌 Web UI”）；桌面界面必须原生（ADR-026）。
- 禁止普通 Rust 的 `unsafe` 块、`unsafe fn`、`unsafe impl`、`mem::forget`，以及任何无容量上限的容器累积；汇编仅按 ADR-015 例外执行。
- 禁止暗黑模式、隐藏导出、强制账户/联网、排行榜/连胜/羞耻驱动与行为操纵。
- 禁止以“最佳安全实践/行业标准/检查清单”替代威胁模型、证据与代价分析。
- 禁止编造工具/模型结果、文件内容或外部事实；禁止以采用率/星数/主流共识替代正确性证据。
- 禁止以 RTFM、苦难、加班或“大佬”叙事作为设计、文档与贡献的证据。
- 禁止把测试图片、`base64` 内容、API Key 或凭据写入仓库、日志、事件与提交信息。
- 禁止用“最佳实践”或“业界惯例”替代本项目证据；引用外部实践必须写明适用条件与失效条件。
- 禁止用 AI 生成内容补足缺失证据；AI 只能整理已核验材料。

## 9. 完成定义与提交

一个工作单元完成需同时满足：

0. **信号链完备**（`docs/guides/signal-chain-completeness.md`）：工具/采样/测试
   交付的验收标准是“输出包含可归因信号”，不是“工具不崩溃”。null/空/零是歧义
   证据，须区分正确的空与错误的空（前置缺失）；歧义无法区分时**必须提问**；
1. 对应 `tasks.md` 任务可勾选，且 `checklist.md` 有可判定的 Check；
2. `fmt` / `clippy` / `test` 全绿，新增行为有正向与失败路径测试（含零 unsafe、有界性与
   资源释放测试）；
3. 涉及布局、CI、EOL 的改动跑过对应门禁脚本；
4. 文档与进度同步（spec/tasks/checklist/CHANGELOG/README 中受影响者）；可观察变更须同批更新
   `CHANGELOG.md` 的 `[Unreleased]`（提交即记录，SB-002，2026-12-29）；
5. 证据落在 `artifacts/` 或在文档中可定位。
6. 设计与变更记录含形式审查、正负和解、三重时间依据与 0 信任校验（`docs/guides/philosophy.md` §8.1）；
   ADR“复审触发”节优先写成“绑定命令 + 判定规则”，命令失效即触发复审（ADR-046，日期仅作辅助）。
7. 并发/性能改动附并发设计档案、一手文献依据、同夹具前后测量与回退验证（ADR-015）。
8. 自由与安全审查：退出/导出/离线/默认值可撤销可用；安全措施有威胁模型、证据、代价与失效条件（NFR-218/219）。
9. 不伪造/未知显式、反进步叙事、文档假设与复审日期已核对（NFR-220—222）。
10. 证据层级与三次复查已执行；不可逆决策附设计与回退证据。
11. **知难行易**：开工前有任务认知卡（方向/目标/用户意图/判据/非目标），手段选择晚于认知；歧义已提问或登记（`docs/guides/knowing-before-doing.md`）。
12. **标准研读前置**：开工前完成相关标准化文献（ISO／IEEE／国标／官方文档／规范／建议）的启发式研读并落盘（`docs/guides/software-engineering-process.md` §1.6）；新标准或新域先补基线登记再开工（`docs/guides/standards-baseline.md`）。
13. **融洽性计算**：开工前 `pre` 阶段通过（要求—检查点—手段三元组无反例）；批次提交前跑 `mid --independent`，收口跑 `end --strict`；反例全部登记到 `specs/001-whcode-harness/coherence/counterexamples.md`，未登记反例按阻断处理（`docs/guides/coherence-audit.md`、ADR-085）。完整公理清单、无程序条目与待办充分性计算方法见 `docs/guides/axiom-system.md`；两套编号（本文件的章节号、`COH-` 条目、`A01`—`G04` 公理）不得互换。
14. **ZCode 4.2.0 全量对齐**：功能与 UI 变更须在对等矩阵登记四态并给出 ZCode 证据路径、目标 FR 与复审触发；未登记差距不得勾 Check；净室实现，不复制目标代码、品牌资产与文案（ADR-105／NFR-224）。
15. **并发与工具链**：涉及并发的改动附设计档案与同夹具测量，默认并行且受全局有界执行器约束；新增工具一律 Rust，不得引入 Python 执行路径（ADR-106／ADR-107／NFR-223／NFR-225）。

提交约定（用户已授权代理自行提交）：

- 采用 trunk-based，小步提交；消息用 `type(scope): 摘要`，正文写“为什么”；
- 每次只暂存本次相关文件，不用 `git add -A`；不提交 `local/`、`target/`、`vendor/`、本地状态；
- 提交后回报：改了什么、证据在哪、还有哪些未取得。

## 10. 不确定时

- 任务方向、目标或用户真实意图不明：先写任务认知卡并提问，不得先选手段或开工（`docs/guides/knowing-before-doing.md`）。
- 需求歧义：先查 `spec.md` 与 ADR；仍不明确则向用户提问，不自行假设后大规模实现。
- 设计冲突：新开 ADR 或在既有 ADR 上追加修订记录，再改代码。
- 平台/性能结论：没有目标平台实测就写“阻塞”，并给出复现所需的命令与环境。
- 发现既有文档与磁盘事实不一致：以可复现命令的结果为准，同步修正文档并在提交信息中说明。
- 不知该读哪些标准：从 `docs/guides/standards-baseline.md` 起步按任务域启发式选读（`docs/guides/software-engineering-process.md` §1.6）；边界模糊按“读”处理。
