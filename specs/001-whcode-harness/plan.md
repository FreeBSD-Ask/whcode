# Implementation Plan: WHCode — Rust 原生 LLM 编码 Harness

**Branch**: `001-whcode-harness` | **Date**: 2026-10-20 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/001-whcode-harness/spec.md`

**Note**: This template is filled in by the `/speckit-plan` command; its definition describes the execution workflow.

## Summary

为 WHCode——Rust 原生 LLM 编码 Harness——建立可追踪、可验证、可恢复、指标可复现的全量需求基线与实施设计。基线源文本为《WHCode 技术任务书 v3.0》（`source-whcode-taskbook-v3.md`）。本计划覆盖任务书 M0—M9 全部里程碑：M0 平台可行性与基线冻结（建议 MVP）、M1 存储与事件基座、M2 会话/任务应用服务、M3 LLM 与上下文、M4 SDD 门禁状态机、M5 TUI/CUI、M6 Web UI、M7 BSD SSH、M8 可选执行运行时、M9 优化与发布。

技术路线：Cargo 多 crate workspace（`whcode-domain`/`app`/`llm`/`store`/`speckit`/`tools`/`runtime`/`tui`/`cui`/`web`/`ssh`/`gui`/`platform`/`bin`），DuckDB 作为唯一默认持久化后端（每工作区一个数据库文件、应用层单写者服务串行化写入），TUI/CUI/Web/SSH 四端共享同一应用服务层，外部工具执行采用“意图记录—执行—结果登记”协议，运行时（JavaScript/Python/Shell）一律在受控子进程中执行。

## Technical Context

**Language/Version**: Rust（工具链版本由 M0 锁定；具体稳定版号在 M0 基线报告中冻结，当前候选为最新 stable）

**Primary Dependencies**: tokio（异步运行时）、duckdb（Rust crate，原生依赖）、ratatui + crossterm（TUI）、clap（CUI）、serde/serde_json（产物与协议）、Web API/WebSocket 为自研“单线程非阻塞多路复用”服务器（`crates/whcode-bin/src/serve.rs`，未引入 axum）、russh 0.64.1（SSH 服务端，ADR-030）——复核 2026-10-25：原“axum/russh 或等价，属 `[待验证]`”（research.md R-05、R-06）已由交付事实定案——Web 选型随 M6 交付（T090—T095）结清；SSH 服务端随 ADR-030（2026-10-24 批准，T096—T098）结清，BSD 平台验收按 ADR-013 延后，恢复须新 ADR。证据：`crates/whcode-bin/src/serve.rs` 模块文档（自研 HTTP/WS 服务器、std `TcpListener` + 非阻塞 socket）、`grep -rn "axum" crates/*/Cargo.toml`（零匹配）、`crates/whcode-ssh/Cargo.toml`（`russh = "0.64.1"`）、`docs/adr/ADR-030-ssh-server-russh.md`

**Storage**: DuckDB（默认且唯一，ADR-001；未经 ADR 批准不得增加第二默认后端）

**Testing**: cargo test（单元/集成/属性测试）、Nextest（并行选择）、Criterion 或等价基准夹具（NFR 测量）、CUI JSON 契约测试、平台 CI 矩阵（FreeBSD/OpenBSD/NetBSD/DragonFly/Windows）

**Target Platform**: Windows 11 amd64（`x86_64-pc-windows-gnullvm`，ADR-073 唯一验收目标；旧 msvc 三元组保留为回退通道）；FreeBSD 为完整平台证据通道（硬门禁，不作验收结论）；NetBSD 随 CI 自动运行（仅证据）；OpenBSD/DragonFly 延后（代码与文档保留，恢复须新 ADR 并补齐证据链）

**Project Type**: 多 crate workspace——本地 TUI + 自动化 CUI + Web 服务 + SSH 入口的单仓库项目（非库/非单一 CLI）

**Performance Goals**: 以任务书 §5.2 的 NFR-201—210 候选预算为起点，M0 基线报告冻结后方可作验收承诺；事件写入吞吐候选 ≥ 2,000 条/秒、会话切换 ≤ 200 ms、概览查询 p95 ≤ 50 ms、单页查询 p95 ≤ 30 ms

**Constraints**: 单写者事务一致性与检查点同事务提交（FR-403/ADR-007）；有界队列与满载语义（§5.3、§7.3）；历史注入有界（FR-105/FR-505）；Web 默认仅监听 127.0.0.1（FR-606）；秘密默认脱敏（FR-203）；运行时子进程隔离（ADR-008）；不承诺跨组件 exactly-once（§0.3-8）；桌面 GUI 若实现必须原生、禁止浏览器套壳（ADR-026）

**Scale/Scope**: 17 个 crate（含构建前置 `whcode-dev`，不链接 DuckDB）、22 张核心表（schema v17）、NFR-101—107 与 NFR-201—222、里程碑 M0—M9（D-15 另列）、31 项验收 V-001—V-307、14 项待决策 D-01—D-14（另有 2026-10-23 新增的 D-15 GUI 形态铁律，见 `docs/matrices/decisions.md`）、12 项登记风险 R-01—R-12（来源追溯见 spec.md）。FR／任务／Check 的当前数量以机器为准：`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts --json`（2026-11-23 实跑为 FR=185／任务=422／Check=494）；本段不再手写这三个数，避免历史快照漂移（ADR-101 支柱二）。旧的“86 条 FR／14 个 crate／里程碑 M0—M10”为 2026-11 初快照，已并入机器事实源。

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

`.specify/memory/constitution.md` 当前为**未批准的模板占位**（全部为 `[PRINCIPLE_*]` 占位符）。按 [checklists/requirements.md](./checklists/requirements.md) 校验说明第 6 条，本轮门禁以任务书冻结基线替代：

| # | 门禁 | 判据来源 | Phase 0 前结论 |
|---|---|---|---|
| C-01 | 默认持久化后端仅 DuckDB；增补第二默认后端必须先有批准 ADR | 任务书封面、ADR-001、§9.1 | PASS——计划未引入任何其他默认存储 |
| C-02 | 架构基线 ADR-001—010 不可绕过；变更必须走 ADR | §2 | PASS——结构与接口均映射至既有 ADR（见下表） |
| C-03 | 前端不得直接触库；一律经应用服务 | ADR-003/005 | PASS——`whcode-tui/cui/web/ssh` 仅依赖 `whcode-app` 接口 |
| C-04 | 外部副作用不得承诺 exactly-once；必须走意图—执行—登记 | §0.3-8、ADR-007 | PASS——`tool_executions` 与恢复协议按此建模 |
| C-05 | 不受信任脚本不得进入主进程 | ADR-008、§10.2 | PASS——运行时全部为子进程 worker |
| C-06 | 未验证能力不得表述为已交付；性能数字须有测量条件 | §0.1、NFR-2xx、§5.2 测量纪律 | PASS——候选指标一律标注 `[待验证]` 并归属 M0 |
| C-07 | 规范用语（MUST/SHOULD/MAY/TBD）与需求属性标记保持 | §0.1/§0.2 | PASS——spec.md 逐条保留 P0/P1 与 `[硬性]/[架构]/[优化]/[待验证]` |
| C-08 | SDD 门禁由程序实施，提示词不构成门禁 | G-05、FR-308 | PASS——阶段校验归属 `whcode-speckit` + `whcode-app` |

**ADR 映射（C-02 支撑）**：ADR-001→`whcode-store` 单文件工作区；ADR-002→写者服务；ADR-003/004/005/009→`whcode-app` 共享命令面 + 四端适配器；ADR-006→`Event Router` 双队列分离；ADR-007→`whcode-tools` 意图协议；ADR-008/010→`whcode-runtime` 子进程与平台分开验收。

**Phase 1 后复评**：结构、数据模型与契约（data-model.md、contracts/）逐项核对 C-01—C-08，无新增违例。Web/SSH 依赖选型（C-06 相关）保持 `[待验证]`，未表述为已冻结；DuckDB 在 BSD 的构建风险（C-01/C-06 交叉项）列为 M0 Go/No-Go 条件，而非静默降级。（复核 2026-10-25：上句“保持 `[待验证]`”为 Phase 1 复评时的历史结论，已被交付事实取代——Web 选型随 M6 交付（T090—T095）定案为自研“单线程非阻塞多路复用”HTTP/WebSocket 服务器（`crates/whcode-bin/src/serve.rs`，未引入 axum）；SSH 服务端选型随 ADR-030 定案（russh 0.64.1，T096—T098），仅 BSD 平台验收按 ADR-013 延后，恢复须新 ADR。）

## Project Structure

### Documentation (this feature)

```text
specs/001-whcode-harness/
├── spec.md              # 需求基线（/speckit-specify 产出）
├── plan.md              # 本文件（/speckit-plan 产出）
├── research.md          # Phase 0 产出：决策与备选
├── data-model.md        # Phase 1 产出：实体、状态迁移、事务与游标规则
├── contracts/           # Phase 1 产出：跨端与对外契约
│   ├── app-service.md   #   应用服务命令/事件/快照契约
│   ├── cui-cli.md       #   CUI 命令树、退出码、JSON schema
│   ├── event-schema.md  #   事件类型与持久化等级
│   ├── sdd-artifacts.md #   SDD 产物规范化 schema 与门禁规则
│   └── runtime-protocol.md # 子进程运行时协议
├── quickstart.md        # Phase 1 产出：验证运行指南
├── checklists/
│   └── requirements.md  # 规格质量校验清单（自动产物）
├── checklist.md         # 验收检查点（本管道第四步）
├── tasks.md             # /speckit-tasks 产出
└── source-whcode-taskbook-v3.md  # 需求源文本（只读基线）
```

### Source Code (repository root)

```text
Cargo.toml                    # workspace 根
crates/
├── whcode-domain/            # 领域类型、状态枚举、事件类型、门禁结果（无 UI/网络/DB 依赖）
├── whcode-app/               # 命令处理、权限检查、用例编排、状态快照、阶段门禁调用
├── whcode-llm/               # Provider 抽象、流式响应、重试、计量、追踪级别
├── whcode-store/             # DuckDB schema、迁移、写者服务、读取连接、事务、清理、导出
├── whcode-speckit/           # 工作流配置、Markdown 解析、产物校验、追溯、Converge 门禁
├── whcode-tools/             # 工具注册、权限策略、执行意图与结果登记
├── whcode-runtime/           # 运行时 provider、payload 校验、worker 子进程协议
├── whcode-tui/               # ratatui/crossterm 界面与会话树、事件流、diff 预览
├── whcode-cui/               # clap 命令、JSON/JSONL 输出、退出码
├── whcode-web/               # HTTP API、WebSocket、认证与 Origin 校验、静态前端
├── whcode-ssh/               # SSH 认证、会话隔离、终端尺寸、受限入口
├── whcode-gui/               # 规划中（T150 创建）：原生桌面 GUI，只读 v1；iced + tiny-skia（ADR-027）
├── whcode-platform/          # OS 差异：进程/信号/PTY/路径/资源探测（cfg 集中于此）
└── whcode-bin/               # 主程序、配置加载、日志初始化、feature 装配
tests/
├── unit/                     # 与 crate 内联测试之外的跨模块单元测试
├── contract/                 # CUI JSON、事件 schema、SDD 产物、三端一致性契约测试
├── integration/              # 存储—事件—检查点—恢复—门禁端到端场景
├── crash/                    # 崩溃注入：步骤边界、执行前/后、登记前（V-105、V-307）
├── stability/                # 稳定性脚本与指标采集（默认 5.5 小时，ADR-033；24/72 小时可选深检）
└── fixtures/                 # 数据集生成器（10 万事件、1 万任务）、损坏产物样例
.github/scripts/
├── platform-matrix/          # 依赖记录与交叉检查脚本（五平台 workflow 在 .github/workflows/）
└── benchmarks/               # 基线性能报告脚本（V-006）
docs/
├── adr/                      # ADR-001—010 及后续决策记录
├── matrices/                 # 平台兼容矩阵、三端功能能力矩阵、运行时能力清单
└── guides/                   # CUI 手册、TUI 键位、Web 部署与安全、灾难恢复
```

**Structure Decision**: 采用任务书 §6.2 的 13-crate Cargo workspace，`crates/` 下按 domain→app→service→store→adapter 单向依赖；`tests/` 分为 unit/contract/integration/crash/stability/fixtures 六类；CI 与基准脚本、ADR 与矩阵文档独立成目录以承载 §12.2 交付物。crate 名允许在实现前调整，但依赖方向与“前端不直接触库”（ADR-003）不变；两个尚无稳定接口的模块优先在同一 crate 内以模块边界表达，避免过度拆分（§6.2）。

## Complexity Tracking

> **Fill ONLY if Constitution Check has violations that must be justified**

**违规：无。** C-01—C-08 全部 PASS，本节不启用。

记录两项**非违规的观察项**（不构成门禁违规，仅登记以便后续复核）：

| 观察 | 说明 | 处置 |
|---|---|---|
| O-01 依赖面较宽 | Web/SSH 服务端 crate 选型未定（`[待验证]`），触及 C-06 边界 | 不表述为已交付；M0/M6/M7 依平台验证证据定案（research.md R-05/R-06）。复核 2026-10-25：选型已定案并关闭——Web 为自研“单线程非阻塞多路复用”服务器（`crates/whcode-bin/src/serve.rs`，无 axum）；SSH 服务端为 russh 0.64.1（ADR-030，T096—T098），BSD 平台验收按 ADR-013 延后，恢复须新 ADR |
| O-02 范围大（M0—M9 单 feature） | 与“一个 feature 一个 spec”的常规粒度相比偏大 | 属用户明确决定的范围（全量基线 + M0 起步）；tasks.md 以里程碑为阶段边界，M0 为建议 MVP |

## ZCode 4.0 对齐增量（2026-11-30，任务书 v4）

本节是任务书 v4（TB-06—TB-13）与 ADR-105—108 的实施设计摘要；不替代既有 M0—M9
里程碑，也不改变平台验收范围。

### 技术路线

1. **对等矩阵**：`research/zcode4-comparison/` 的域级清单收敛为面级矩阵；矩阵是受校验
   产物，四态为已对齐／部分／缺／有意差异；每行绑定 ZCode 证据、WHCode 锚点、FR 与
   复审触发。矩阵与 `SURFACES` 分工：前者管 ZCode 对齐面，后者管四端能力登记。
2. **会话投影**：`whcode-app` 新增只读投影层，把事件表映射为 turn 头、用户输入、
   assistant 正文、reasoning、工具调用、artifact、子代理、hook 与 timeline marker；
   快照原子替换、增量连续、gap／epoch 重同步、迟到帧拒绝；`whcode-web` 的 WS 通道
   只投递投影帧，前端不自行推导状态。
3. **前端布局**：Web 先落地共享滚动视口＋sticky composer＋864／1280 宽度体系（T440，
   已完成）；GUI 在 iced 中用等价布局收口（FR-812），TUI 保持行模型；不引入 WebView。
4. **侧栏与工作台**：`whcode-store` 按批次迁移组织态字段与索引；`whcode-app` 提供
   会话／任务组织命令与审计；GUI／Web 共用字段级 join 语义；分屏布局是前端本地状态，
   连接按 workspace／topic 复用。
5. **新增能力**：Goal、动态工作流、技能目录／Hook、自动化、分享扩展、供应商解析链、
   多模态与反馈通道按 FR-818—825 分批；默认关闭、可撤销、有界；与铁律冲突的插件市场、
   移动远控与 Bot 登记不排期。
6. **并发执行器**：新增全局有界执行器（CPU 池＋I/O 并发上限）；turn 独立工具、MCP、
   LSP、索引、检索、Web 请求、门禁与 GUI 后台任务按面接入；DuckDB 保持单写者；每个
   并行面按 NFR-216 交档案、按 NFR-217 测量。
7. **复核与重写**：17 个 crate＋`tests` 逐 crate 复核，四级结论落
   `artifacts/crate-review-<date>.md`；重写先契约与失败路径测试，一次一个 crate／子系统，
   可单独回退。
8. **工具链**：新增 Rust 门禁入口（`whcode-xtask`），按 B1—B5 迁移 26 个根脚本＋8 个
   子目录脚本；删除 `requirements-dev.txt` 与 CI 的 Python 步骤；新增
   `toolchain_no_python` 契约。

### 受影响 crate

- `whcode-app`：投影层、Goal、编排、组织态命令、并发执行器接线；
- `whcode-store`：组织态字段／索引、Goal 与自动化实体、迁移；
- `whcode-web`：投影帧、布局（T440 已完成）、命令面板、设置与预览；
- `whcode-gui`：布局收口、分屏、命令面板、设置与预览；
- `whcode-tui`：输入区与对话流语义；
- `whcode-tools`：Goal 斜杠解析、Hook／技能工具面；
- `whcode-llm`：多模态与供应商解析链；
- `whcode-mcp`／`whcode-lsp`：握手与查询的并行接入；
- 新增 `whcode-xtask`：门禁与工具链统一入口（不链接 DuckDB）。

### 数据与迁移

- 组织态、Goal、自动化、Hook 信任等新实体按批次进入 `data-model.md` 与迁移；本计划
  不冻结 schema 版本，避免与实施顺序耦合。
- 现有 JSON 语义列继续按 ADR-036 使用 `VARIANT`；新列同口径。
- 所有迁移必须先备份、可回退；不得绕过 `whcode-store` 单写者。

### 风险与和解

| 风险 | 和解 |
|---|---|
| 面级矩阵维护成本高、上游漂移 | 域级清单先行；基线 commit 绑定；上游变化触发复审 |
| 原生 GUI 对 Web 布局的等价实现困难 | Web 试点先验证结构；GUI 按 FR-812 收口，未完成登记“部分” |
| 并发与资源铁律冲突 | 全局有界执行器；共享写者串行；测量决定去留；不达标回退 |
| 工具链迁移期双实现 | 分批、旧／新输出对照、契约防复活；未完成登记缺口 |
| 重写导致行为漂移 | 先契约与失败路径测试；一次一个 crate；可单独回退 |
