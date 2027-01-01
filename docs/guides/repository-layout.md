# 仓库分层与目录分类原则

**日期**： 2026-10-21（2026-10-24 修订：`ci/` 整体迁入 `.github/scripts/`） | **适用**： 全仓库 | **强制级**： 新增文件必须归入下表之一，建新顶层目录需先有 ADR

> 路径映射：2026-10-24 起 `ci/` 不再作为顶层目录，原 `ci/**` 全部迁入 `.github/scripts/**`。
> 历史记录（ADR、CHANGELOG、`specs/` 的任务与检查点、`artifacts/` 证据）中的 `ci/` 路径
> 按此映射解读，不回写历史。

本仓库按“**产品代码 / 验证 / 交付（产物与资源） / 治理 / 本地**”分层，每类一个顶层目录，
依赖方向单向（产品 → 被验证 → 交付与治理），本地产物永不入库。`research/` 属治理层
（研究证据），与 `docs/`（治理文档）和 `specs/`（需求基线）解耦（ADR-045）。

## 1. 顶层目录职责

| 目录 | 类别 | 职责 | 入库规则 |
|---|---|---|---|
| `crates/` | 产品代码 | 17 个成员 crate（含构建前置 `whcode-dev`），按 §6.2 单向依赖（domain → app → 服务 → 前端适配器） | 入库 |
| `tests/` | 验证 | 六类测试：unit / contract / integration / crash / stability / fixtures；每类有 README | 入库 |
| `docs/` | 治理文档 | `adr/`（决策记录）、`matrices/`（平台/能力/决策矩阵）、`guides/`（操作指南）、`analysis/`（对规则与流程的分析性审计，不承载需求承诺）、`features/`（面向功能的规格文档：目标、状态机/口径、验收场景、回退与证据锚点，005 REC-010）、`remote/`（远程项目导航与数据同步的 WHCode 适配规范，ADR-127）、`i18n/`（界面语言集与归并规则证据，FR-848）、`browser-use/`（浏览器扩展与本机 HTML 预览边界，FR-843）、`builtin-provider-maintenance/`（内置供应商目录差异登记，FR-838）、`coding-plan/`（账号与计费面登记，FR-838）、`git/`（worktree 与设备管理适配，FR-836）、`ui/`（界面面级对齐说明，FR-832 起）、`v4-refactor/`（V4 投影与协议适配说明，FR-831）、`web-remote-control/`（手机远控边界登记，FR-847）、`desktop/`（桌面集成与数据目录适配，FR-846） | 入库 |
| `research/` | 治理（研究证据） | 外部参照与调研证据：对照、差距登记、参照路径、存疑项、上游源码分析（如 `zcode-comparison/`、`dsh-comparison/`）；**不承载需求承诺**，研究结论转化为承诺须走 G0—G5 门禁（ADR-045） | 入库（引用的外部源码克隆不入库，仍在 `local/`，以路径+commit 指向） |
| `engineering-doctrine/` | 治理（可移植） | 工程哲学与开发准则的独立版本，供其他项目复制；不依赖本仓库代码 | 入库 |
| `.specify/` | 治理（工具链） | Spec-Kit 1.0.13 模板、PowerShell 脚本、集成清单与项目宪法（`memory/constitution.md`）；`feature.json` 为当前 feature 指针，切换时产生显式差异；spec-kit 集成声明与特性配置（用户工作流依赖；隐藏目录不入布局门禁检查范围，2026-10-24 登记） | 入库（2026-10-24 全量纳入） |
| `specs/` | 治理（需求基线） | 规格、计划、任务、清单、契约；`source-*.md` 为只读源基线 | 入库（源基线禁改） |
| `artifacts/` | 交付产物 | 依赖记录、基准报告、M0 报告等运行期证据 | **默认忽略**；治理报告（如 `m0-report.md`）经 `.gitignore` 放行后入库 |
| `assets/` | 交付（资源） | 可再分发的内置资源：`fonts/`（完整 OFL 字体、许可原文、`SOURCES.md`）；`certs/`（内置 Mozilla 根证书包 `ca-bundle.pem`、MPL-2.0 许可原文与 `SOURCES.md`，ADR-040）；`brand/`（品牌母版 `logo.svg` 与 `SOURCES.md`；窗口图标／favicon 由 `whcode-xtask brand-assets` 派生并入库，ADR-061） | 入库（仅允许 OFL 等可再分发许可；新增资源类型需 ADR） |
| `vendor/` | 交付（二进制） | 预编译 DuckDB（SHA256 校验后解包，PROVENANCE 留证） | **忽略**（可再生成） |
| `local/` | 本地 | 临时脚本、探测脚本、运行日志、下载缓存与旧发布目录（不出库；一次性脚本与日志由 `whcode-xtask clean --scope script` 回收，下载缓存与旧发布目录由 `--scope download` 回收） | **忽略** |
| `target/` | 本地 | Rust 构建产物（含 `git worktree list` 登记工作树的 `target/`；由 `whcode-xtask clean --scope target` 回收） | **忽略** |
| `state/` | 本地 | 环境工具自动重建的状态目录（内容不可控，视为不存在） | **忽略** |
| `.github/` | 治理（流程与自动化） | `workflows/`（`platform-verification.yml` 为 push／PR 唯一测试入口：Windows（验收）、FreeBSD（硬门禁证据通道）、OpenBSD/DragonFly；`platform-verification-scheduled.yml` 为每周 schedule／手动 dispatch 专项（NetBSD、extreme_scale、性能预算、桌面型测试、action 联网审计、Code Scanning 零告警、覆盖率试点，SA-010 拆分）；`build-release.yml` 以 `profile: [debug, release]` 矩阵承担工作区构建（debug）与发布链路（release：打包安装验证、SHA256、TUI/Web 冒烟、artifact 上传），tag `v*` 时创建/更新 GitHub Release；`long-run.yml` 为手动 5.5 小时长跑）；`scripts/`（原 `ci/`：平台矩阵、打包与门禁脚本；门禁与打包入口为 `whcode-xtask` 子命令，如 `check-release`、`docs-style`，不再含 Python 脚本）；PR/Issue 模板；`dependabot.yml`（每日依赖与 Actions 更新，仅开 PR、不自动合并） | 入库 |

根文件只允许工程清单（`Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`、`rustfmt.toml`、`clippy.toml`）、
标准开源文件（`LICENSE`、`README.md`、`CONTRIBUTING.md`、`SECURITY.md`、`CODE_OF_CONDUCT.md`、`CHANGELOG.md`）、
依赖供应链策略（`deny.toml`）、架构约束（`architecture.toml`；crate 依赖声明、文件行数上限与
豁免，`whcode-xtask arch-check` 判定，REC-004／005）、
多语言入口（`README.<locale>.md`；2026-11-17 用户指令收敛为中英两套，仅存 `README.en.md`，前缀白名单保留供将来增补）、
代理协作入口（`AGENTS.md`）与编码策略文件（`.gitattributes`、`.editorconfig`）；点开头条目不受
`test_layout` 枚举限制，其中 `.specify/` 已按治理工具链入库，其余点开头目录仍视为本机工具状态；由 `test_layout` 门禁强制。

## 2. crate 内部分类（§6.2 单向依赖）

```text
whcode-domain   ← 叶子：状态/事件/错误/门禁/审计/追踪类型，禁止依赖任何内部 crate
whcode-platform ← 唯一允许平台分支（cfg(target_os) / CARGO_CFG_*）的 crate
whcode-app      ← 命令编排/权限/快照；禁止依赖前端与存储实现
whcode-store    ← 唯一 DuckDB 链接点与写者服务
whcode-llm / whcode-speckit / whcode-tools / whcode-runtime ← 领域服务
whcode-tui / whcode-cui / whcode-web / whcode-ssh / whcode-gui ← 前端适配器：只依赖 whcode-app，禁止触库（`whcode-gui` 已交付，见 ADR-027／T150）
whcode-bin      ← 装配根：配置、日志、feature 组装
whcode-dev      ← 构建前置：DuckDB 载荷下载/校验/解包；不链接 DuckDB、不依赖内部 crate
```

由 `tests/contract/test_layering.rs` 可执行强制：前端不触库、domain 零内部依赖、前端互不依赖、
平台分支集中。

## 3. 命名与放置约定

- 新 crate 进 `crates/whcode-<域>/`；新测试按性质进 `tests/<六类之一>/`，并在该类 README 登记；
- 新自动化脚本按平台进 `.github/scripts/platform-matrix/`；测量与门禁入口统一为 `whcode-xtask` 子命令，测量产物写 `artifacts/`（`.github/scripts/benchmarks/` 已不存在）；通用门禁/打包脚本放 `.github/scripts/` 根级；
- 新文档按用途进 `docs/{adr,matrices,guides,analysis,features,remote,i18n,browser-use,builtin-provider-maintenance,coding-plan,git,ui,v4-refactor,web-remote-control,desktop}/`；需求变更走 `specs/` 流程，**不**写进 docs；
- 新外部参照/调研证据进 `research/<主题>/`（如 `research/zcode-comparison/`、`research/dsh-comparison/`），按域拆分、
  以路径+commit 指向外部克隆；研究结论转化为承诺须走 G0—G5 门禁并落 `specs/` 或 ADR（ADR-045）；
- 新内置资源进 `assets/<类型>/`：只放可再分发许可的文件，逐项在 `SOURCES.md`（或同级说明）
  记录上游、版本、许可与 SHA-256；完整字体的运行子集由 `whcode-xtask subset-fonts` 生成，不手工改；
- 运行期证据写 `artifacts/`（不入库），要版本化的治理结论写 `docs/` 或放行清单中的 artifacts 文件；
- 临时/探测脚本一律放 `local/`（不入库；一次性脚本与运行日志由 `whcode-xtask clean --scope script`
  回收，
  长期工具、凭据与考据数据在其保留清单中显式豁免——2026-10-24 规则更新）；下载缓存与旧发布
  目录同属 `local/`，由 `--scope download` 回收，参考源码克隆与凭据永久保留（AGENTS.md §7.2）。

## 4. 反模式（禁止）

- 在 crate 里新建 `utils.rs` 杂物间——工具按域归属 crate，或提升到 `whcode-domain`；
- 把“待办脚本”放仓库根或 `docs/`——进 `local/` 或删除；
- 在产品代码里写死路径/版本（如 `vendor/duckdb/<version>` 之外的硬编码）——版本经配置与环境变量注入；
- 文档之间绕过链接互相复制内容——一律链接到唯一出处（spec → ADR → 矩阵 → 指南）。

## 5. 文档生命周期（SA-007，2026-12-27）

- **活跃**：`docs/guides/`、`docs/adr/`、`docs/matrices/`、`specs/` 的现存登记，随批更新；
- **历史**：带日期快照（如 `docs/guides/project-status.md` 2026-11-21）与 `artifacts/` 的评审记录，
  首段须标“历史快照／已过期”，结论不得作为当前进度引用；
- **归档**：被取代且不再被引用的文档可移入 `docs/archive/`（启用前须改 `test_layout` 的
  docs 子目录分类与本文件）；归档前用 `git grep` 核对入链；
- 复用规则：`docs/guides/` 的新文档须在 `docs/guides/README.md` 登记索引，索引遗漏视为结构缺口。
