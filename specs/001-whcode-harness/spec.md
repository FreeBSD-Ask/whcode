# Feature Specification: WHCode — Rust 原生 LLM 编码 Harness

**Feature Branch**: `001-whcode-harness`

**Created**: 2026-10-20

**Status**: Draft

**Input**: User description: “根据指定文本建立工程”；源文本：`specs/001-whcode-harness/source-whcode-taskbook-v3.md`（《WHCode 技术任务书 v3.0》，2026-10-20，产品需求、架构约束、验收标准、里程碑与风险决策的统一基线）

**基线修订（2026-11-30，用户指令）**：新增
`source-whcode-taskbook-v3-rev-2026-11-30.md`（v3.1，TB-01—TB-05）：DuckDB 引擎与 CLI
2.0.1；数据库工具链只允许 DuckDB CLI 与 Rust（Python 数据库工具已淘汰）；CodeQL 必选
Rust；自有 Rust 代码零 `unsafe`。TB-01—TB-03 已于 2026-11-30 本地实施；CI 未运行，
按 ADR-037 不以本地结果冒充通过。

**ZCode 4.0 对齐修订（2026-11-30，用户指令）**：新增
`source-whcode-taskbook-v4-zcode40-alignment.md`（v4，TB-06—TB-13）：以 ZCode `v4.0.0`
（commit `a4b44451`）为功能与 UI 1:1 对齐基线，四态矩阵、无未登记差距；无法对齐项在
原有基础上新增或登记有意差异；并发优先（能并发的并发、能多线程的多线程，受 NFR-211／
216 与有界执行器约束）；既有 17 crate 复核、需要重写的一律重写；工具链一律 Rust、
禁止 Python 执行路径；DuckDB 2.0.1 基线保持不变。FR-809—FR-828、NFR-223—NFR-225 与
ADR-105—ADR-108 已登记；试点 T440／Check 512 本地完成，其余为 missing。

**构建体积修订（2026-12-01，用户指令）**：新增
`source-whcode-taskbook-v4-rev-2026-12-01.md`（TB-14）：dev profile `line-tables-only`、
release 去符号、release 主程序 ≤ 40 MiB；每个检出单一 `target/`；CI 缓存键统一；
按阈值及时清理；`whcode-xtask cache report/prune` 为 Rust 入口。FR-829、NFR-226、
ADR-109、T458、Check 530 已登记并本地取证；未取得 CI 缓存命中率与 BSD／ARM64 体积。

**范围决定**：本 spec 完整收录任务书全部需求基线（FR-101—FR-710、NFR、验收标准、里程碑 M0—M9）；用户故事按里程碑切片，M0 为建议 MVP 起步范围（须先通过 M0 风险验证，平台与性能承诺方可冻结）。实现层细节（crate 划分、表结构、批次参数）见 `plan.md`。

**ZCode 4.2.0 对齐增量（2026-12-08，用户指令）**：新增
`source-whcode-taskbook-v6-zcode420-alignment.md`（v6，TB-15—TB-19）：功能与 UI 的 1:1 对齐基线
由 `v4.0.0`（commit `a4b44451`）改为 `4.2.0`（commit `82a618d43999f50b22115cfba5d602ec2c6b9e8b`，
2026-12-07，无 tag），覆盖会话摘要、Composer 附件与编辑态、轮次导航、工作区顶栏与 Changes 浮层、
worktree 设备视图、远程项目五态导航、供应商扩展、子代理模型覆盖、技能目录诊断、Hook 未绑定提示、
浏览器扩展与本机 HTML 预览边界、分享降级、反馈上报、桌面文件关联与数据目录迁移、i18n 语言集收敛与
自动化顶栏等二十个面。与 WHCode 铁律冲突的面（Chrome 扩展运行期加载、云端加油包、手机远控）登记为
可选默认关闭或登记不排期，不承诺默认开启（ADR-123、NFR-218）；净室复刻只采行为规格与结构证据，
不复制目标代码、品牌资产与文案（NFR-224）；既有安全、资源、零 unsafe、SQL 只在 store 与前端预算
约束一律不变。FR-830—FR-849、T460—T479、Check 532—551 已登记；本批只立项不实施，判据引用的
ZCode 4.2.0 证据位于 `local/zcode-src/` 下的源码与文档对照（引用按现有惯例省略前缀）。

## User Scenarios & Testing *(mandatory)*

<!--
  用户故事按任务书里程碑 M0—M9 切片：US-n ↔ M-(n-1)。每片对应任务书既有的退出标准（§11、§12.1），
  可独立验收。优先级映射：核心交付链（M0—M4，任务书 P0 为主）为 P1；三端接入（M5—M7）为 P2；
  运行时与发布（M8—M9，任务书 P1 为主）为 P3。
-->

### User Story 1 - M0 平台可行性与基线冻结 (Priority: P1，MVP)

工程团队在 **Windows 11 amd64**（唯一验收目标，ADR-013）上，用锁定版本的工具链完成 Workspace 骨架、嵌入式单文件数据库（DuckDB，ADR-001）原生构建、TUI 最小闭环、事件写者原型与基线性能测量；产出 ADR-001—ADR-010 的批准记录，冻结平台矩阵与候选性能预算（或经 ADR 修订）。FreeBSD 为完整平台证据通道（硬门禁，2026-10-31 用户指令，不作验收结论）；NetBSD 随 CI 自动运行（仅平台证据）；OpenBSD/DragonFly BSD 仍**延后**（ADR-013），均不进入本轮验收结论。

**Why this priority**: 任务书 §12.1 规定进入大规模实现前必须先完成 M0；DuckDB 原生依赖在硬目标失败时需要 Go/No-Go 决策，是全部后续工作的前提（ADR-010、R-01）。平台范围已收敛为单一目标，避免因无环境平台长期无法收口（ADR-013）。

**Independent Test**: 在 Windows 11 amd64 执行构建、数据库冒烟（创建/事务写读/关闭重启/迁移）、TUI 启动-输入-resize-退出-异常恢复、写者原型幂等与批次测试，并运行固定数据集基准脚本产出基线报告；全部留有证据记录。

**Acceptance Scenarios**:

1. **Given** 锁定工具链版本与 Workspace 骨架，**When** 在 Windows 11 amd64 执行构建与依赖记录脚本，**Then** 产出一份含 Rust/DuckDB/编译器/OS 四类版本的依赖记录（已取得：`artifacts/deps-windows.txt`）（V-001）
2. **Given** 空数据库路径，**When** 依次执行创建数据库、事务写读、关闭重启、迁移冒烟，**Then** Windows 11 amd64 通过并留存日志（V-002）
3. **Given** 最小 TUI 原型，**When** 执行启动、键盘输入、终端 resize、退出与异常恢复测试，**Then** Windows 11 amd64 通过并留存证据（V-003；启动项已自动取证，交互四项待人工）
4. **Given** 事件写者原型与固定数据集，**When** 注入重复幂等键、批次提交与写入错误，**Then** 幂等键去重、关键事件确认与错误传播行为符合协议；基线性能报告按统一测量纪律产出，候选指标被冻结或经 ADR 修订（V-005、V-006）

**覆盖需求**：§9 平台矩阵（按 ADR-013 收敛）、NFR-201—222（冻结对象）、ADR-001—014、ADR-013、V-001—V-007、D-01/D-02/D-03/D-04/D-06/D-12/D-14

---

### User Story 2 - M1 存储与事件基座 (Priority: P1)

系统提供版本化 schema 与可重复迁移、单写者服务（有界队列、幂等键、批量提交、写入确认）、稳定游标分页查询、备份/归档/清理/压缩工具与数据库监控。任何前端尚未存在，能力经 CUI 之外的存储测试与原型命令验证。

**Why this priority**: 会话、事件、检查点、SDD 产物全部依赖持久化与事件游标基座（ADR-001/002）；任务书 M1 是 M2—M4 的硬前置。

**Independent Test**: 对已迁移数据库执行断连补拉、崩溃重启一致性、幂等重复提交、清理/压缩与活跃会话保护测试（V-103—V-108 中存储相关项），全部可在无 UI 的测试夹具上运行。

**Acceptance Scenarios**:

1. **Given** 客户端断连后依据持久化游标重连，**When** 补拉事件，**Then** 关键事件完整无缺失，任何内容采样或脱敏均有可查询标记（V-103）
2. **Given** 已确认提交的事务，**When** 终止进程并重启，**Then** 状态与关键事件保持一致（V-104）
3. **Given** 同一幂等键重复提交，**When** 写者服务接收，**Then** 返回既有结果或确定的冲突，不重复创建状态转换（V-106）
4. **Given** 清理或 compact 操作，**When** 执行，**Then** 预览、确认、审计与活跃会话保护生效；compact 副本校验成功后方能切换文件，报告记录数据库/WAL/已用与可用块统计（V-107、FR-509、FR-510）

**覆盖需求**：FR-501—FR-510、§7.3 事务与写入队列、§7.4 备份导出迁移、D-05/D-10

---

### User Story 3 - M2 会话与任务应用服务 (Priority: P1)

统一应用服务（whcode-app 层）提供会话与任务命令（创建/恢复/重命名/归档/删除/列出、任务列表/详情/重试/中止）、权限检查、状态快照与统一错误语义；任务状态常量在代码、数据库与 CUI JSON Schema 中使用同一套枚举。

**Why this priority**: 三端共享业务能力的前提（ADR-003、G-06）；没有应用服务层，后续 LLM、SDD 与界面都无挂载点。

**Independent Test**: 以测试夹具直接调用应用命令（不经 UI）：10 万事件会话切换仅返回元数据与有界尾部且游标稳定；任务概览返回阶段分布/完成度/阻塞/活跃任务；错误码与权限拒绝语义一致（V-101、V-102 相关项）。

**Acceptance Scenarios**:

1. **Given** 10 万事件的会话，**When** 切换会话，**Then** 仅加载元数据、概览、上下文指针和有限活跃尾部，分页游标无重复无遗漏（V-101、FR-102、FR-106）
2. **Given** 会话命令集合，**When** 执行创建/恢复/重命名/归档/删除/列出，**Then** 权限检查、阶段门禁与错误语义统一，结果为版本化状态快照（FR-101、FR-103、FR-104）
3. **Given** 1 万任务与固定阶段分布的数据集，**When** 查询任务概览，**Then** 报告 p50/p95/p99 且满足 M0 冻结后的性能预算（V-102）

**覆盖需求**：FR-101—FR-106、§3.1 状态常量、§8.2 状态快照

---

### User Story 4 - M3 LLM 调用与上下文管理 (Priority: P1)

LLM Provider 抽象提供流式响应、请求取消、重试、模型计量与供应商错误归一化；统一事件类型与四级追踪（off/metadata/redacted/full）；上下文按预算注入并返回游标与截断原因。

**Why this priority**: Harness 的核心职责（G-03、G-04）；事件链路与追踪级别是三端可观察性与安全默认值的共同基础（FR-201—FR-208、D-05）。

**Independent Test**: 用桩 Provider 固定响应速率与 chunk 大小：断连重连按游标补拉；redacted 级别下疑似秘密字段脱敏；上下文注入返回 items+next_cursor+consumed_budget+truncated_reason；流式积压时关键状态转换不丢失（V-101、V-103、V-104 相关项）。

**Acceptance Scenarios**:

1. **Given** 追踪级别 redacted，**When** 记录一次流式调用，**Then** 疑似秘密字段脱敏、链路按 request_id/session_id/task_id/tool_call_id 串联、token/延迟/成本入账且估算值带估算标记（FR-203、FR-204、FR-207）
2. **Given** 上下文预算，**When** 注入历史，**Then** 有界读取并返回截断原因，用户可查看预算、装入来源与截断原因（FR-105、FR-108）
3. **Given** 流式事件积压，**When** 系统合并 UI 更新或降低展示频率，**Then** 关键状态转换不静默丢失且留下可查询标记（FR-206、FR-208）

**覆盖需求**：FR-107、FR-201—FR-208、FR-616、§4.2 事件可靠性分级

---

### User Story 5 - M4 SDD 门禁状态机 (Priority: P1)

可配置、可版本化的 SDD 工作流（Constitution → Specify → Plan → Tasks → Implement → Converge）作为应用层状态机运行：产物解析为版本化结构、Clarify/Analyze 门禁、双向追溯、Converge 验收核对、解析纠偏重试、人工强制放行审计；每次模型调用显式注入当前阶段角色。

**Why this priority**: G-05 要求门禁由程序实施（门禁失败时应用服务拒绝阶段转换，而非仅追加提示词）；这是产品区别于普通聊天 Harness 的核心能力。

**Independent Test**: 构造违规产物夹具：未解决高优先级澄清阻止 Plan；Analyze 检出遗漏需求、孤儿任务、无效引用、循环依赖与覆盖不足；连续两次纠偏失败进入 blocked；force-advance 留完整审计；三端显示同一阶段状态（V-201—V-207）。

**Acceptance Scenarios**:

1. **Given** 含未解决高优先级澄清项的 spec，**When** 请求进入 Plan 阶段，**Then** 转换被应用服务拒绝（FR-307、V-202）
2. **Given** spec/plan/tasks 三类产物，**When** 执行 Analyze，**Then** 检出遗漏需求、孤儿任务、无效引用、循环依赖和未覆盖验收项，未通过阻止 Implement（FR-306、V-203）
3. **Given** 模型产物解析连续两次纠偏失败，**When** 第三次仍失败，**Then** 任务标记 blocked 并保留错误与原始产物（FR-309、V-204）
4. **Given** 人工 `force-advance --reason`，**When** 越过门禁，**Then** 审计记录含 actor、reason、跳过的门禁、相关产物版本与时间戳（FR-312、V-206）
5. **Given** Converge 对任务验收条件核对，**When** 存在 fail/not_tested 项，**Then** 生成差异报告，任务不得静默变为完成（FR-310、FR-311、V-205）

**覆盖需求**：FR-301—FR-314、§4.3.3 产物规范

---

### User Story 6 - M5 TUI 与 CUI (Priority: P2)

TUI（会话树、任务、上下文、事件、Spec 状态、diff 预览）与 CUI（稳定命令树、明确退出码、版本化 JSON 输出）接入同一应用服务；三端命令校验、权限、门禁与业务结果一致；共享功能能力矩阵。

**Why this priority**: 本地主交互形态（G-06、ADR-003/009）；在应用服务就绪后交付，风险已被 M0 原型缓解（V-003）。

**Independent Test**: 同一组业务命令分别在 TUI 与 CUI 执行，最终状态、权限与错误码一致（V-109 部分）；CUI JSON 输出带 schema_version，错误对象含 code/message/retryable/details；CUI 为脚本提供非交互路径。

**Acceptance Scenarios**:

1. **Given** 同一工作区，**When** TUI 与 CUI 执行同一命令，**Then** 最终状态、权限判定与错误码一致（FR-604、V-109）
2. **Given** CUI 任意命令加 `--json`，**When** 执行，**Then** 输出含 schema_version，错误对象含 code/message/retryable/details（FR-602、§8.1）
3. **Given** 任一端产生更改，**When** 另一端在线，**Then** 更改可见；断线端可从持久化游标补齐（FR-605）
4. **Given** 登记表把某命令在某端登记为预留或排除，**When** 该端调用该命令，**Then** 返回结构化 `not_supported`（CUI 退出码 55）而非 404 或静默成功，且未登记的命令被对等门禁拦截（预留编号 620／621；V-112）

**覆盖需求**：FR-601、FR-602、FR-604、FR-605、FR-610、FR-612、FR-613、FR-614、FR-615；前端对等增补（预留编号 619—625，正式登记由收口任务统一更新）与 V-112

---

### User Story 7 - M6 Web UI (Priority: P2)

独立原生 Web UI（非 TUI 的 PTY 镜像）经 HTTP API / WebSocket 访问同一应用服务；前端状态由同一事件流驱动；默认仅监听 127.0.0.1，对外监听必须显式启用身份验证、Origin 检查与安全配置。

**Why this priority**: 第三交互端，复用 M5 已建立的命令契约与事件流（ADR-004、FR-603、FR-609）；安全默认值是发布硬门槛（V-110）。

**Independent Test**: 浏览器完成会话/任务/历史/追踪/SDD/清理/运行时业务操作；断线重连补拉事件；默认绑定仅回环地址；未启用认证的对外监听被拒绝启动（V-109、V-110）。

**Acceptance Scenarios**:

1. **Given** 默认配置，**When** 启动 Web 服务，**Then** 仅监听 `127.0.0.1`；改为对外监听且未显式启用认证/Origin 检查时启动失败（FR-606、V-110）
2. **Given** 浏览器会话，**When** 执行与 TUI/CUI 相同的业务命令，**Then** 权限、门禁与最终状态一致，且无需 PTY 模拟（FR-609、ADR-004、V-109）
3. **Given** WebSocket 连接，**When** 校验连接，**Then** 通过来源校验、身份认证、授权检查与消息大小限制，token 不经 URL query 传递（§10.2）
4. **Given** Web 请求一条登记为预留的路径（如未接线的 SDD 门禁命令），**When** 处理请求，**Then** 返回 HTTP 501 与同码 JSON 信封而非 404；上下文与 diff 读取与 TUI／GUI 同源且有界（预留编号 620／622；V-112）

**覆盖需求**：FR-603、FR-605、FR-606、FR-609、FR-610；前端对等增补（预留编号 619—625，正式登记由收口任务统一更新）与 V-112

---

### User Story 8 - M7 BSD SSH 接入 (Priority: P2)

SSH 服务端作为独立传输入口在 FreeBSD、NetBSD 上提供公钥认证、会话隔离、终端尺寸变化与安全退出；OpenBSD 与 DragonFly BSD 不再作为原生安装目标，改由 WHCode 内置 SSH 客户端控制（FR-611、ADR-011）。默认仅开放受限的 WHCode 交互入口，不授予任意系统 Shell。

**Why this priority**: BSD 平台的核心接入形态（G-01、ADR-005）；M0 仅取得客户端侧原型，V-004 服务端证据尚未取得，此处交付完整能力。

**Independent Test**: 在 FreeBSD/NetBSD 目标设备上分别执行服务端公钥认证、resize、断连重连、会话隔离与权限边界测试；在 Windows 与四类 BSD 上执行内置 SSH 客户端连通性、受限命令、超时与输出上限测试；任一平台无法完成时记录明确阻塞原因（不以单一平台代替，R-02）。

**Acceptance Scenarios**:

1. **Given** FreeBSD/NetBSD 上的 SSH 服务端，**When** 使用公钥认证连接，**Then** 认证成功、会话隔离、终端尺寸变化与安全退出均正常（FR-607、V-004）
2. **Given** SSH 默认配置，**When** 用户请求系统 Shell，**Then** 默认拒绝；任意 Shell 仅作为显式独立权限授予（FR-608、§10.2）
3. **Given** SSH 会话执行业务命令，**When** 与其他端对比，**Then** 复用同一应用服务，不存在每会话各自打开数据库写入（ADR-005）
4. **Given** OpenBSD 或 DragonFly BSD 目标，**When** 通过内置 SSH 客户端连接并执行受限命令，**Then** 仅公钥认证生效、命令白名单或受限子系统拦截越权命令、超时与输出上限触发并留记录、外部操作按 ADR-007 登记（FR-611、ADR-011）

**覆盖需求**：FR-607、FR-608、FR-611、ADR-005、ADR-011、R-02

---

### User Story 9 - M8 可选执行运行时 (Priority: P3)

Runtime Provider 接口（探测、能力声明、版本指纹、执行、取消、结果归一化）与子进程 worker；能力等级 Full/Restricted/ShellOnly；JavaScript（受限引擎或独立 Node payload）、Python（子进程 worker）、Shell 与 Windows Git Bash payload 按独立 payload 交付；未启用运行时不影响核心启动。

**Why this priority**: 运行时全部为 P1 能力且不得阻塞首个可用版本（D-12、FR-704、G-07）；Boa/RustPython 不得被表述为完整 Node.js/Python（R-08、D-08、D-09）。

**Independent Test**: 关闭全部可选运行时 feature 后主程序仍可运行（V-301）；各运行时通过固定兼容性测试集并声明具体限制；能力不足时返回结构化错误；超时清理子进程树并保留 stderr 尾部；引用未启用运行时的任务在执行前被阻止（V-301—V-306）。

**Acceptance Scenarios**:

1. **Given** 所有可选 runtime feature 关闭的默认构建，**When** 启动主程序，**Then** 核心功能可用，差异按实际文件与 RSS 报告（FR-704、V-301）
2. **Given** 任务引用未启用的运行时，**When** Analyze 或执行前检查，**Then** 阻止执行并说明原因与替代建议（FR-710、V-306）
3. **Given** 脚本执行超时，**When** 终止，**Then** 子进程及子进程树按平台策略清理，stderr 尾部保留且状态可恢复（FR-705、V-305）
4. **Given** 在执行意图提交后、外部操作期间与结果登记后分别注入中断，**When** 恢复，**Then** 不确定操作标记为 unknown 并要求核对、幂等重试或人工决策（FR-407、FR-410、V-307）

**覆盖需求**：FR-701—FR-710、§4.7.1 兼容边界、D-07/D-08/D-09

---

### User Story 10 - M9 优化与发布 (Priority: P3)

按 M0 冻结的性能预算做优化（候选指标达标或经 ADR 修订）、5.5 小时稳定性测试（ADR-033）、数据库压缩与恢复验证、跨平台发布包、部署与安全文档、ADR/风险台账/兼容矩阵/已知限制交付。

**Why this priority**: 优化与发布收尾依赖全部功能里程碑；任务书禁止以未验证的未来能力声称已完成（R-12）。

**Independent Test**: 运行 5.5 小时压力测试（ADR-033）并记录 RSS/CPU/线程/WAL/队列深度/提交与查询延迟等时间序列；包含慢客户端、请求失败、断网、磁盘不足、写入失败、重启、终止子进程、迁移中断情形；所有强制验收通过，剩余偏差形成公开限制说明（§11.5、§12.2）。

**Acceptance Scenarios**:

1. **Given** 常规功能测试已通过，**When** 运行至少 5.5 小时稳定性测试（ADR-033），**Then** 产出规定指标的时间序列报告，并区分产品缺陷、环境限制与测试工具偏差（§11.5）
2. **Given** M0 冻结的性能预算，**When** 发布前测量，**Then** 达标或形成修订预算的 ADR；测量纪律记录 OS/硬件/编译类型/工具链/数据库版本/数据规模/采样窗口（NFR-201—210、V-006）
3. **Given** 发布清单，**When** 交付，**Then** 包含源码仓库与各 crate、锁定工具链与五平台构建脚本和 CI 配置、schema 与灾难恢复说明、CUI/TUI/Web 文档、事件 schema 与脱敏规则、SDD 夹具、运行时能力清单与许可证清单、基准脚本与稳定性报告、ADR 与已知限制（§12.2）

**覆盖需求**：NFR-101—107、NFR-201—222、§11.5、§12.2、D-11

---

### Edge Cases

- 外部工具在崩溃前已执行副作用但结果尚未登记：恢复时不得宣称操作从未发生，必须标记 `unknown` 并要求核对、幂等重试或人工决策（FR-407、FR-410、ADR-007、R-07）
- 事件队列饱和：关键事件必须背压、失败返回或触发安全停止，不得静默丢弃；展示快照可合并丢弃（ADR-006、§4.2 分级）
- 大段 prompt/response/工具输出：有界 payload、引用化、分块写入；超预算截断并记录标记，不得静默删除（R-05）
- 慢客户端：单个慢 WebSocket/SSH 客户端不得阻塞其他会话的状态广播（§6.3）
- 重复幂等键：返回既有结果或确定冲突，不重复创建状态转换（§7.3）
- 子进程终止：Windows 处理子进程树，BSD 处理进程组、信号与残留（§10.2、FR-409）
- 运行时缺失/不兼容：返回结构化错误，不静默跳过任务（FR-708）
- 模型产物解析失败：报告无法解析段落、重复 ID、未识别字段，保留原文，禁止静默丢弃（FR-309、R-06）
- 清理后物理空间未缩小：输出数据库/WAL/已用块/可用块统计并解释 `VACUUM` 语义限制，不承诺释放文件空间（FR-510、R-10）
- 迁移中断：迁移失败时数据库不得被误标记为新版本（§7.4）
- LLM 请求失败/断网/磁盘不足/写入失败：纳入 5.5 小时稳定性测试情形（§11.5）

## Requirements *(mandatory)*

### Functional Requirements

**会话、上下文与历史（任务书 §4.1）**

- **FR-101**: 系统必须支持创建、恢复、重命名、归档、删除和列出会话（P0）
- **FR-102**: 系统必须在切换会话时仅加载元数据、概览、上下文指针和有限的活跃尾部（P0）
- **FR-103**: 系统必须随时生成工作区与当前会话的任务总览（阶段分布、完成度、阻塞任务、活跃任务）（P0）
- **FR-104**: 系统必须按需返回当前任务详情、依赖、步骤、产物引用、最近事件和失败原因（P0）
- **FR-105**: LLM 上下文注入必须按预算读取历史，禁止将整个历史集合一次性载入内存（P0）
- **FR-106**: 系统必须支持稳定游标分页；滚动方向、排序键与游标语义必须明确定义（P0）
- **FR-107**: 系统必须支持上下文压缩和摘要指针；压缩后仍可查阅原始历史（P1）
- **FR-108**: 用户必须能查看当前上下文预算、实际装入内容的来源与截断原因（P1）

**LLM 调用透明性（§4.2）**

- **FR-201**: 统一事件类型：请求开始、流式增量、请求完成/失败、上下文状态、进度变化、工具调用开始/结束、运行时终止与持久化异常（P0）
- **FR-202**: 实时事件可广播；断线重连后可依据持久化游标补拉事件（P0）
- **FR-203**: 提供追踪级别 off/metadata/redacted/full；默认不把秘密凭据写入日志（P0）
- **FR-204**: 通过 request_id、session_id、task_id、tool_call_id 串联一次调用的完整链路（P0）
- **FR-205**: CUI 支持 JSON/JSONL 事件查询与导出，并在导出中注明脱敏策略（P0）
- **FR-206**: 流式事件积压时可合并 UI 更新或降低展示 chunk 频率；不得静默丢失关键状态转换（P0）
- **FR-207**: 记录 token 数、模型参数、延迟和成本；估算值标记为估算，供应商计量值另行保存（P1）
- **FR-208**: 追踪记录提供完整性标记（缺失 chunk、脱敏、降采样、持久化失败）（P1）

**Agent Turn 循环（2026-10-28 新增，ADR-044；交付归属 M3 扩展）**

- **FR-718**: 一次 `llm run` 编排一轮 agent turn：循环执行“中止检查→预算检查→消息组装→模型 step→终止判定→工具执行与结果回填（接线后）”；终止条件为模型返回无工具调用、迭代上限、用户取消或预算超限；所有终止均以可查询事件显式记录，不静默截断（P0）
- **FR-719**: turn 迭代硬上限默认 16（可配置），达上限显式终止并记录事件；每轮模型 step 沿用单次调用的 chunk 数（1024）与输出字节（1 MiB）上限，超限显式标记 truncated（P0）
- **FR-720**: 模型请求支持 system/user/assistant/tool 四角色消息数组；openai/anthropic/gemini/ollama/cohere 五协议请求体映射一致；单条 user 消息与现行行为等价（P0）
- **FR-721**: 每轮消息组装按上下文预算加载（FR-105 契约：items/next_cursor/consumed_budget/truncated_reason）；预算不足以容纳下一轮时显式终止 turn 并报告原因；不静默压缩（自动压缩属后续需求）（P0）
- **FR-722**: turn 内全部关键事件（请求开始/完成/失败、工具调用开始/结束）以 domain `EventKind` 稳定名经 store 写者落 `events` 表，payload 不含正文；turn 内 user/assistant/tool 消息轮次落 `messages` 表；turn_id 贯穿 turn 内事件与信封（扩展 FR-204 关联链）；信封 events 数组命名与 `EventKind` 稳定名收敛（P0）
- **FR-723**: 单会话同进程至多一个活跃 turn；用户取消经现有 `.live`/`.cancel` 标记机制在每轮迭代与每个 chunk 前生效（“下一 chunk 边界生效”语义不变）（P0）
- **FR-724**: 模型返回工具调用而工具执行未接线时，记录 ToolCallStarted/ToolCallFinished（state=unknown、未接线标记）并终止 turn；不得静默忽略或伪造执行结果；工具系统（P0-2）接线后以真实执行替换（P0）
- **FR-725**: 工具注册表（whcode-tools）：每个工具登记稳定名、描述、参数 JSON Schema 子集与副作用范围声明；重名/别名冲突拒绝注册；提供 provider 可见清单供模型请求 tools 数组组装（ADR-048）（P0）
- **FR-726**: 内建工具六件套：read_file、write_file、edit_file（精确串替换+唯一性校验）、list_dir、glob（有界遍历）、grep（字面/单正则，结果有界）；读工具不修改工作区，写工具 产出 diff 摘要而非全文（ADR-048 §2.2）（P0）
- **FR-727**: 工具执行经 store tool_exec 三步登记（record_intent→mark_running→record_result），终态三值 succeeded/failed/unknown；崩溃恢复经 recover_uncertain 标记 unknown、不重放副作用；事件 ToolCallStarted/ToolCallFinished 落 events 表且 payload 不含正文与工具结果（FR-410、FR-722 口径）（P0）
- **FR-728**: 模型工具调用解析与回填：openai 兼容族 tool_calls 帧解析（其余协议标 [待验证]）；turn 内按声明顺序串行执行，每轮工具调用数硬上限（默认 8，可配置）；结果以 role:“tool” 消息回填下一轮，超 64 KiB 截断并附 truncated 标记；结果正文不进事件与日志 （ADR-048 §2.3—2.6）（P0）
- **FR-729**: 工具安全边界：路径参数解析为工作区内相对路径，拒绝绝对路径、.. 越界与工作区外目标；执行前经 authz 权限面；输入校验拒绝未知字段与类型不符（ADR-048 §2.7）（P0）
- **FR-730**: 流式生成重试（whcode-llm decorator）：失败发生在首个 chunk 之前且错误可重试（WhError.retryable）时按有界策略重放（默认 5 次、基准 1s、×2、单次上限 30s、总预算 60s）；429 的 retry_after_ms 优先于固定退避；退避睡眠取消感知；尝试次数并入传输快照 reconnect_attempts；chunk 已发射后的失败一律上抛（safe_to_retry 判据），重启请求失败不得以流结束伪造成功（ADR-050）（P1）
- **FR-731**: turn 预算压力下的请求视图折叠（ADR-051）：预算压力触发时将内存消息数组折叠一次——保留最早 user 锚点 + 预算内尾部窗口，中段折叠为带边界说明的摘要消息（确定性、无 LLM）；messages 表历史不删不改，折叠指针经 compress_context 落context_windows 表；折叠成功以 ContextState(compressed=true) 事件落表并继续循环，折叠后仍超或再超则显式终止；每 turn 至多折叠一次（P1）
- **FR-732**: 子代理编排（whcode-app）：模型经 spawn_subagent 工具调用委派子任务，执行器同步嵌套 run_turn（独立 request_id/turn_id、同一会话落表）；硬上限三重——每 turn 子代理数 ≤ 3、递归深度 = 1（子代理不得再 spawn）、子 turn 迭代上限继承请求；超限结构化拒绝不中断父 turn（ADR-052）（P1）
- **FR-733**: 子 turn 事件落父会话（session_id=父、request_id=子请求），父 turn 的ToolCallStarted/Finished 关联 tool_call_id；子 turn 终止原因与末轮正文以 role:tool 结果回填父循环，子代理失败为结构化失败不伪造成功；父取消在子 turn chunk 边界生效（FR-722/FR-723 口径；ADR-052）（P1）
- **FR-734**: 工具清单随请求下发：LlmRequest 携带工具清单（registry.provider_manifest），openai 兼容族映射到请求体 tools 数组（其余协议映射随各自能力登记）；此前工具定义从未随请求下发——真实供应商的 tool_calls 依赖该能力，桩剧本测试不受影响（ADR-048 追加；〔未实现〕T231 登记）（P1）
- **FR-735**: 技能最小集（whcode-app）：`.whcode/skills/<name>/SKILL.md` 扫描与
frontmatter 解析（name + description）；技能描述注入 turn 的 system 消息
（description 截 200 字符，技能数上限 10）；正文由模型按需 read_file 读取；
SKILL.md 引用的相对路径文件必须存在且可达（门禁强制）；坏文件跳过并记 warning
（ADR-053）（P1）
- **FR-736**: MCP 客户端最小集（whcode-mcp，ADR-054）：stdio transport——显式配置
`.whcode/mcp.json`（服务器 ≤ 8、enabled 开关、无自动发现；无配置文件=功能关闭、
坏配置=显式报错）驱动的子进程会话：spawn（最小环境注入 + 显式 env 回填，凭据值
不入日志与事件）→ initialize 握手（2025-06-18，未知版本中止）→ newline 分帧
JSON-RPC 2.0 请求/响应配对；请求超时默认 30s（上限 600s）由看门狗线程到点
terminate_tree 解锁阻塞读（turn 取消令牌同权、50ms 轮询）；shutdown/Drop 关
stdin→宽限→terminate_tree→reap，进程树终止复用 whcode-platform（Windows
taskkill /T /F 口径）（P1）
- **FR-737**: MCP 工具投影与权限面（ADR-054）：tools/list（跟随 cursor、每服务器
工具 ≤ 64）投影为 `mcp__<server>__<tool>` 命名空间工具并入 turn 工具清单（描述截
500 字符、inputSchema ≤ 4 KiB、MCP 清单总预算 ≤ 64 KiB 超限按序丢尾）；调用走与
内置工具同一条三步登记与 role:tool 回填，权限面 fail-closed 一律按 WorkspaceWrite
（SessionCreate）判定；参数只验 JSON 对象形态（inputSchema 契约由服务器侧执行）；
连接失败以 system 消息显式告示（不静默）；结果取 content[].text 拼接，isError 按
失败回填（P1）
- **FR-738**: MCP Streamable HTTP 传输（whcode-mcp，ADR-055）：`url` 端点（与
  `command` 互斥、显式配置）驱动请求-响应传输——每请求一次 POST（JSON-RPC 帧为
  请求体），`initialize` 响应头 `Mcp-Session-Id` 捕获并回带于后续请求，
  `notifications/initialized` 202、`shutdown` 尽力 DELETE 结束会话（best-effort）；
  超时由 ureq 请求超时承担（默认 30s、上限 600s），取消在请求前置检查（阻塞中的
  请求不可中断，见 ADR-055 §5 复审触发）；远程仅 https、http 仅限回环
  （127.0.0.1/localhost/::1），远程明文拒绝；本轮不含 OAuth 与 SSE（P1）
- **FR-739**: whcode-day／whcode-night 主题层（ADR-057 决策 2；2026-11-17 用户批准由
  zcode-day／zcode-night 更名，冻结色值不变）：精确色值由批次 R 从
  ZCode 基线（`local/zcode-src`，commit `3c5b227`）提取并冻结；**主题保证铁律**——
  既有四套主题（amoled-night 纯黑 `#000000`／eink-day／eink-night 墨水屏口径真灰
  R=G=B、避免大面积中间灰与渐变／terminal-green 纯黑＋`#00FF00`）的精确色值与可用性
  不可稀释，whcode 主题为新增而非覆盖；四套主题色值由双端 hex 断言测试锁定且为每批
  结题前置；GUI／Web 经 `theme.switch` 切换；默认主题为 whcode-night（2026-11-06 用户
  批准切换，2026-11-17 随主题更名；默认值可见可改可撤销）（P1）
- **FR-740**: 视觉 token 单一事实源（ADR-057 决策 3）：色板／间距／字号／圆角／层级
  token 一处定义，GUI 与 Web 派生同一来源，一致性由契约测试断言（受校验产物模式）；
  token 派生对既有四套主题渲染零影响（P1）
- **FR-741**: GUI 对话流式渲染：turn 执行期间逐块增量呈现正文与工具卡进度；markdown
  最小集（标题／列表／代码块／行内码）原生渲染，不嵌入浏览器引擎；超长消息与消息
  列表虚拟化或有界（复用既有游标，不无界累积）（P1）
- **FR-742**: Web 对话页：WS 逐块推送、服务端直出无 JS 降级（显示有界尾部快照）；
  首屏 JS ≤ 50 KB gzip、CSS ≤ 20 KB、DOM ≤ 2000 节点预算不破（P1）
- **FR-743**: 工具调用卡：四端语义一致（事件源 `ToolCallStarted`/`Finished`），GUI／Web
  卡片形态，CUI／TUI 结构化文本；参数与输出展示一律经脱敏管线（`redacted` 标记贯穿，
  正文不入事件 payload 的口径不变）（P1）
- **FR-744**: 工具级交互审批 broker（后端）：权限规则（允许／询问／拒绝）、审批请求与
  决定落审计事件；拒绝语义与 FR-604 对齐（`permission_denied` 不可重试）；broker 不
  新增常驻线程、队列有界（P1）
- **FR-745**: 双端审批交互：四态决定（批准／拒绝／仅本次／记住规则）对齐 ZCode 域 C
  勘察；破坏性工具默认确认；记住规则写入本地权限规则存储并可在设置页撤销（P1）
- **FR-746**: 会话侧栏对齐：搜索／排序／归档分组；GUI 与 Web 同形态语义（P2）
- **FR-747**: 任务／todo 面板：依赖、重试计数、进度呈现（`task.overview` 数据面）（P2）
- **FR-748**: 检查点浏览：列表＋差分摘要查看；回滚执行依赖后端能力，缺则本 FR 显式
  降级为浏览并登记缺口，不伪造可回滚（P2）
- **FR-749**: 子代理运行视图：运行中／完成／失败状态与产出摘要（`whcode-app::queue`
  编排面）（P2）
- **FR-750**: 技能库浏览与 MCP 服务器状态面板：连接状态、工具清单、超时配置展示（P2）
- **FR-751**: 权限模式设置页：审批规则查看／撤销、工具权限规则管理；Web 设置页扩展＋
  GUI 设置视图（P2）
- **FR-752**: 会话分享导出：脱敏导出包（默认排除凭据、追踪原文、`redacted` 之外的
  敏感项），本地文件落盘，不内置上传／联网；威胁模型与代价入 ADR-057 安全小节（P3）
- **FR-753**: 预览机制（CDP＋Playwright）评估结论登记：做或不做及理由；未评估前不得
  引入（P3）

**Phase 1 执行层契约（ADR-060，2026-11-07 用户批准；proposal-v3 §4 W1/W2/W7）**

- **FR-754**: 工具审批结果封闭四态（`allowed_once`／`rejected`／`cancelled`／`unavailable`），
  仅 `allowed_once` 放行；无应答者、应答异常与超时一律 `unavailable`（不得降为允许或拒绝）；
  请求只携 `exec_id`（不复制参数）；`approval_asked`／`approval_decided` 成对审计，审计失败
  阻断执行（P0；ADR-060 项 A）
- **FR-755**: 上下文超预算时先以模型生成摘要：独立 `request_id`、`purpose=compaction`、
  显式 `max_tokens`；落 `CompactionStarted`／`CompactionSummary`／`CompactionFinished` 三事件
  （先开后关，崩溃留可检测孤儿锁）；摘要失败回退结构折叠且不阻塞 turn；provider／model／usage
  入 summary（P0；ADR-060 项 B）
- **FR-756**: 失败的模型尝试持久化为 `assistant_attempt` 事件（不进入模型历史）：失败
  `code`／`message`、已收块数、字节数、是否已发出 chunk；事件有容量上限与截断标记（P1；
  ADR-060 项 C）
- **FR-757**: 工具可声明 `timeout_ms`；到期返回结构化超时结果（`tool_timeout`、
  `retryable=false`、`timed_out=true`），不得强杀同进程代码，只停止等待并标记；上限为常量
  （P1；ADR-060 项 D）
- **FR-758**: 保存最近一次成功请求的 usage 作为预算锚点（输入/输出 token、provider/model），
  预算判断＝锚点＋增量估算，锚点缺失回退字符启发式；只存一条（有界）（P1；ADR-060 项 E）
- **FR-759**: 工具可声明输出 schema 与渲染投影（模型面正文与展示面分离）；schema 校验失败
  返回结构化错误；输出仍受统一截断上限（P1；ADR-060 项 F）
- **FR-760**: `turn/start` 在首次模型调用前单独提交（不与迭代事件同批）；未闭合的 turn 在下次
  打开时可判定（`interrupted` 语义）（P1；ADR-060 项 G）
- **FR-761**: Check 证据态与外部评审五态命名对齐（`present`／`wired`／`exercised`／
  `outcome-supported`＋`not-applicable`，缺失为 `missing`）；状态升级必须由可复现证据驱动；
  明确拒绝评分制（P1；ADR-060 项 H）
- **FR-762**: 覆盖率试点：`whcode-app`／`whcode-store` 行覆盖 ≥90%（`cargo-llvm-cov` 可复现），
  阈值与豁免清单成文；CI 先登记非阻断（P2；ADR-060 项 I）
- **FR-763**: 新 ADR 必须含“已知限制／失效条件”节，脚本校验（存量白名单豁免）（P2；
  ADR-060 项 J）
- **FR-764**: 真 API 冒烟：sensenova 单条冒烟，凭据缺失自跳过且不得记为通过，结果归档；
  凭据不入日志与事件（P2；ADR-060 项 K）
- **FR-766**: 界面语言扩展至十三套（简体中文、繁体中文、英语、日语、朝鲜语、俄语、法语、
  西班牙语、德语、阿拉伯语、印地语、乌尔都语、孟加拉语；2026-11-08 用户指令追加巴西葡萄牙语、
  印度尼西亚语、土耳其语，现为十六套）：四端文案与 CUI 帮助同源，随二进制
  内嵌；区域标签归一并按类型回退（非英语回退英语，英语回退简体中文，缺键返回键名）；
  PO 源文件随源码交付且与内嵌目录同源校验；阿拉伯语与乌尔都语在 Web 直出文档级书写方向
  （`dir="rtl"`），布局镜像的未完成部分显式登记（P1；ADR-062）
- **FR-765**: 品牌标识：主标志入 `assets/brand/`（来源、许可与 SHA-256 可考）；GUI 窗口图标
  与 Web `/favicon.ico` 由生成脚本从母版派生并入库（运行期零图像解码依赖）；CUI 与 TUI 以
  纯 ASCII 字标标识（`doctor` 顶部、TUI 启动一次与空态视图），放不下时只保留显式空提示，
  不裁切、不顶掉空态语义（P2；ADR-061）

**Phase 2 会话与运维（ADR-059 路线；ADR-063 备份闭环）**

- **FR-767**: 迁移前自动备份：库文件已存在且 schema 版本落后时，在打开主连接前复制到
  `<workspace>/backups/`，记录 SHA-256 与迁移前版本并可复算校验；保留份数有上限（按时间裁剪）；
  `CHECKPOINT` 或复制失败即阻断迁移（不得出现“无备份却已升版”）（P1；ADR-063／P3.4）

**Phase 2 治理与工程（ADR-059 路线；ADR-045 修订）**

- **FR-768**: 工具目录是受校验产物：由 `provider_manifest()` 与工具元数据生成
  （名、说明、参数、副作用、执行预算、输出契约），仓库文档与其逐字节比对、漂移即门禁失败，
  重新生成有确定命令；目录须覆盖每个内置工具恰好一次并记录清单指纹（P2；ADR-045 修订／P7.4）

**Phase 2 会话与历史（ADR-059 路线）**

- **FR-769**: 会话分叉：在源会话的 turn 结束边界（`TurnFinished` 事件；`at_seq = 0` 为
  空分叉）创建新会话，复制该边界前的事件与边界轮尾随消息，源会话不变；谱系
  （`parent_id`／`forked_at_seq`／`inherited_event_count`）与复制幂等键
  （`origin_event_id` 唯一索引）落库；继承事件数与消息数各有常量上限，超限拒绝不截断；
  权限判定与标题默认值在应用层（P1；ADR-065／P3.1）
- **FR-772**: 交付物登记：模型可把工作区内**已存在**的常规文件登记为本会话交付物（每次
  ≤4 个、路径须在工作区内），登记以 `DeliverablePresented` 事件持久化（log-only；仅成功
  调用落、失败不落）；读取面按首次登记顺序去重、有界（≤200 事件／≤200 条）并显式标记
  截断；Web 对话页提供交付物卡，能力面登记 `view.deliverables`（P2；ADR-048 §7.2／P4.7）
- **FR-773**: 模型目录：剖面可声明可选模型目录（`models[]`：标识＋展示文案，≤32 条，
  标识唯一且不含空白），目录非空时剖面默认模型与 `--model` 覆盖都必须是目录成员，非法选择
  在请求发出前拒绝并列出可用标识；目录未声明时选择保持自由。读取面
  `whcode_app::llm::model_catalogue` 与 Web `GET /api/llm/models` 提供选型数据（只读、无网络、
  不含凭据），Web 对话页以选择器与实际模型标识 badge 呈现，能力面登记 `llm.models`
  （P2；ADR-031 修订 2026-11-13／P4.8）
- **FR-774**: 计划模式：会话可处于计划模式（软引导——只注入计划引导段，**不阻止**任何工具调用；
  限制由审批与沙箱独立执行），状态以 `PlanModeChanged` 事件持久化（log-only、Critical；
  最新一条即当前值），模型经 `plan_mode` 工具进入，**退出必须经人复核**（审批伪工具名
  `plan_mode_exit`；无应答面时 fail-closed）；用户经 CUI `session plan --on|--off` 与 Web
  `POST /api/plan` 直接切换（不经审批，来源记 `user`），读面 `whcode_app::plan::current` 与
  `GET /api/plan`；不产生 SDD 任务、不参与门禁与验收（P2；ADR-067／P4.5）
- **FR-775**: 对话剪枝：可把会话回退到某个 turn 边界（`SessionRewound` 事件，log-only、
  Critical；目标必须是 `0` 或 `TurnFinished` 的 `seq`，半截 turn 拒绝），事件与消息**全部
  保留**，派生历史按 `s <= target || s > rewind_seq` 过滤（上下文与对话尾同一口径）；
  能力 `session.rewind`，CUI `session rewind`、Web `GET/POST /api/rewind`
  （P2；ADR-068 决策 1—4／P3.5）
- **FR-776**: 文件前像：每次成功的 `write_file`／`edit_file` 调用登记改前内容
  （`file_preimages`，schema v11；每会话 ≤50 条、内容合计 ≤8 MiB、单文件 ≤256 KiB；
  超限／非 UTF-8／新建文件显式登记跳过原因），失败调用不登记；恢复为破坏族——预览→确认→
  审计（`preimage_restore`，审计失败即不执行），只恢复工作区内路径；Web 提供只读
  `/api/preimages`，写面 v1 限 CUI（P2；ADR-068 决策 5—8／P3.5）
- **FR-777**: shell 工具：模型可执行 bash 脚本（`shell`，参数 `script`＋可选
  `timeout_ms`；缺省 30 s／上限 600 s；cwd 固定工作区根；输出＝退出码＋stdout/stderr
  尾部＋截断与超时显式标记）。治理三层：审批（`SideEffectScope::ProcessSpawn`，
  per-tool 默认 `ask`；“持久允许”仅对白名单命中的**单命令**生效——复合脚本永不免审批，
  bash 图灵完备使任意脚本白名单不可判定）；资源界（超时杀树＋并发闸门＋输出尾部截断
  ＋脚本 64 KiB 上限）；留痕（ToolCallStarted/Finished＋FR-706 检查点四要素）。注册
  三条件缺一不注册：`.whcode/shell.json` 显式 opt-in＋bash 可用探测＋**审批闸门在场**
  （默认构建零 shell，FR-704；非交互装配模型面不可见）；配置写错显式失败；shell 副作用
  不进前像恢复（P2；ADR-070／proposal-v3 P5.1）
- **FR-778**: 出进程 SDK：`whcode sdk` 以行分帧 JSON-RPC 2.0（stdio，单连接，单行 64 KiB
  上限）暴露最小协议——`initialize`（`protocol_version` 协商：主版本兼容、minor 只增、
  破坏性升主版本，D14 不可逆承诺）／`session.create`／`session.open`（焦点会话＋世代＋
  游标快照）／`turn.run`（阻塞至终态，活跃槽上限 1，槽满 busy）／`turn.cancel`／
  `events.follow`（seq 严格递增游标＋generation＝`SessionRewound` 累计世代提示，派生口径
  变化时客户端重算派生视图）；错误复用 CUI JSON 信封（error.data 四字段）；事件出站经
  既有脱敏管线；并发档案＝ADR-071（单写者 stdout、有界出站通道 256、慢消费者关连重放、
  全线程 join 无常驻泄漏、Loom 豁免理由在案）；审批口径与 CUI `llm run` 同装配（无人值守
  决策面属 P6.3）；多语言客户端不交付——契约文档 `contracts/sdk-jsonrpc.md` 为承诺载体
  （P2；ADR-071／proposal-v3 P6.1）
- **FR-779**: 标准基线治理：`docs/guides/standards-baseline.md` 为本仓承认的标准／框架及其现行版本、停用状态与五类判定结论的唯一事实源，并由结构门禁保护——登记行六字段齐全、“本仓判定”取值合法（已覆盖／部分覆盖／缺口／有意偏离／不适用／停用引用锚点）、“已停用与负向事实登记”在场；已停用对象（IEEE 1016-2009、IEEE 730-2014、IEEE 828-2012、ISO/IEC/IEEE 12207:2017、“MISRA Rust”、GB/T 25000.51-2019）在本仓文档中的引用同行带状态注记；门禁默认模式接入 CI，`--strict` 裸引用检查在其覆盖面落账后评估接入（P1；ADR-072／用户指令 2026-11-14 标准全景研读）
  - 判据：Given 仓库任意工作副本，When 运行 `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- standards-baseline`，Then 退出码 0 且输出含“标准基线门禁通过”；When 以 `--strict` 运行，Then 停用对象裸引用（无同行注记）退出码非 0
  - 证据：`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- standards-baseline`（原 `.github/scripts/check-standards-baseline.py` 已删除）；`docs/guides/standards-baseline.md`；`research/standards-alignment/`
  - 依据：用户指令 2026-11-14（标准全景研读，范围“全景含安全关键”、落地“文档＋门禁”）；ADR-072
- **FR-780**: 会话内容检索（关键词阶段，P3.3／ADR-076）：按消息正文做大小写不敏感的
  子串检索，CUI `session search --query`、Web `GET /api/search` 与 GUI 侧栏内容检索同源；搜索词 1—128 字符、
  返回 1—100 条、每条只返回定长片段（80 字符），无命中返回空列表、空/超长/缺参数为显式错误；
  不引入外部扩展（DuckDB `fts` 不在随包 DLL 内），分词与相关性排序显式延后（P2）
  - 依据：`research/synthesis/proposal-v3.md` P3.3；ADR-076；ADR-018（SQL 只在 store）
  - 判据：Given 会话内存在中文与 ASCII 混合正文，When 检索词大小写不同或以 `%`／`_` 参与匹配，Then 命中且 `%`／`_` 按字面量；When 搜索词为空或超过 128 字符，Then 返回 `invalid_state` 而非空列表；When 命中，Then 片段不超过 82 字符且不含换行
  - 证据：`cargo test -p whcode-store search`（6 项）、`cargo test -p whcode-app search`（4 项）、
    `cargo test -p whcode-gui content_search`（1 项）、`cargo test -p whcode-bin content_search`（1 项）、Web 路由与对等合同测试
- **FR-781**: 沙箱强度评估与如实上报（P5.2 第一步／ADR-077）：`doctor` 输出 `sandbox` 块，按“实际
  生效的面”给三档强度——模型无命令执行面为 `none`、仅有工具级控制（cwd 锚点／最小环境／凭据
  剥离／输出截断／超时杀树／并发闸门）为 `partial`、OS 层强制隔离生效且残余缺口清零为 `full`；
  OS 事实只在 `whcode-platform` 给出（`Active` 附机制名、`Unavailable` 附可操作原因），未生效时
  缺口表恒非空且逐条指向 ADR-070 威胁编号；文本与 JSON 同源，配置非法时给出 `sandbox_error`
  而非静默降级为“未启用”；当前两平台均为 `Unavailable`，故 `full` 不可达且不作为承诺（P2）
  - 依据：`research/synthesis/proposal-v3.md` P5.2（强度如实上报，非声称隔离）；ADR-070 的 P5.2
    复审触发；Microsoft Learn《AppContainer isolation》《Launch an AppContainer》；NFR-215
  - 判据：Given 默认构建（`.whcode/shell.json` 不存在），When 运行 `whcode doctor --json`，Then
    `sandbox.strength` 为 `none` 且 `gaps` 非空；Given shell 配置非法，Then `sandbox_error` 非空；
    Given 任意配置，Then `sandbox.strength` 不为 `full`，且文本首行与 JSON 强度一致
  - 证据：`cargo test -p whcode-domain sandbox`（5 项）、`cargo test -p whcode-platform sandbox`
    （2 项）、`cargo test -p whcode-bin sandbox`（4 项）
- **FR-782**: LSP 四查询客户端（封闭集，P5.3a／ADR-078）：`whcode-lsp` 提供
  `textDocument/definition`／`references`／`hover`／诊断（拉取 `textDocument/diagnostic`，
  回退 `textDocument/publishDiagnostics` 缓存）四查询，查询前必发 `textDocument/didOpen`；
  传输为 LSP 基础协议帧（`Content-Length` 必填、UTF-8、单条 1 MiB，超限显式报错不截断）；
  服务器经 `.whcode/lsp.json` 显式 opt-in（≤4 台、参数 ≤16 条、扩展名 ≤16 条），坏配置
  显式失败；结果有界（位置 ≤100、hover ≤2000 字符、诊断 ≤100 条且单条 ≤500 字符）并置
  `truncated` 标记；客户端按查询期存在（reader 线程＋有界通道＋Drop kill→join），不内置
  任何服务器、不做客户端复用；缺能力／超时／进程退出／帧损坏均为显式错误，诊断“拉取与
  推送皆无”返回 `not_supported`（不返回空列表冒充“没有诊断”）；模型工具面属 P5.3b（P2）
  - 依据：`research/synthesis/proposal-v3.md` P5.3（封闭集）；ADR-078；LSP 3.18 官方规范；
    `whcode-mcp` 的 JSON-RPC 客户端与有界通道先例（ADR-054/071）
  - 判据：Given `.whcode/lsp.json` 未配置，When `whcode_lsp::load` 读取，Then 返回空列表且不报错；
    Given 坏 JSON 或超限条目，Then 显式错误；Given 一个按封闭集应答的测试替身，When 握手后
    依次查询四类，Then 每类结果按封闭集解析、`didOpen` 先于查询发出、服务器→客户端请求
    得到 -32601 答复、服务器不答复时在超时内返回 `tool_timeout`
  - 证据：`cargo test -p whcode-lsp`（19 项：transport／config／client 三段，含 `std::io::pipe`
    协议级替身）
- **FR-783**: LSP 四查询的模型工具面（P5.3b／ADR-078）：`lsp_definition`／`lsp_references`／
  `lsp_hover`／`lsp_diagnostics` 四个只读工具（`SideEffectScope::ReadOnly`，无需审批——服务器
  命令与参数来自 `.whcode/lsp.json`，模型只能给文件与位置）；位置参数对外为 **1 基**（`0` 显式
  拒绝），传入执行器前转 0 基；诊断只需文件路径；空结果给出可操作说明（“未找到定义（服务器
  返回 0 处）…”）而非静默空；条数或文本截断在正文显式标注；未配置服务器时不注册四工具
  （FR-704），坏配置在装配期显式失败；执行器由装配根注入（`LspQueryExecutor` trait），
  `whcode-tools` 不依赖 `whcode-lsp`（P2）
  - 依据：`research/synthesis/proposal-v3.md` P5.3；ADR-078（封闭集与工具面归属）；
    ADR-070（工具注入模式）；FR-782（库层四查询）
  - 判据：Given 未配置 `.whcode/lsp.json`，When 构造执行器，Then 返回 `None` 且注册表保持九件；
    Given 坏配置，Then 装配期报错；Given 桩执行器，When 以 1 基行号查询定义，Then 请求坐标为
    0 基且输出为 `path:line:col`；Given 行号 0，Then `invalid_state`；Given 空结果，Then 输出含
    “未找到”并被判定为正确的空
  - 证据：`cargo test -p whcode-tools lsp`、`cargo test -p whcode-bin lsp`
- **FR-784**: 运行时默认启用策略显式化（P5.6／ADR-024 修订 2026-11-15）：四个运行时的
  `default_enabled` 与 `enable_requirement` 由单一策略表给出（当前全部默认关闭），经
  `doctor` 文本、CUI `runtime list` 与 Web `/api/runtimes` 同源输出；未登记的运行时按
  “默认关闭＋先补 ADR”处理；改默认值必须修订 ADR-024 并同批更新守卫测试（P2）
  - 依据：`research/synthesis/proposal-v3.md` P5.6；ADR-024（决策 1—5 维持）；
    FR-704（工具默认关闭）；资源铁律与自由原则（默认值可见、可撤销）
  - 判据：Given `runtime list`／`/api/runtimes`／`doctor`，Then 每条目含 `default_enabled`
    与非空 `enable_requirement`，四项均为 `false`；Given 未登记的运行时名，Then 策略函数返回
    默认关闭并指向 ADR 流程
  - 证据：`cargo test -p whcode-bin runtime`（含 `every_runtime_has_a_policy_and_none_is_default_enabled`
    与 `runtime_list_matches_web_runtimes_shape`）
- **FR-785**: MCP resources 与 instructions（P6.2／ADR-054 修订 2026-11-15）：服务器声明
  `capabilities.resources` 时投影两个合成工具 `mcp__<server>__list_resources`／
  `__read_resource`（冲突不投影并注记）；`resources/list` 跟随 cursor（≤64 条、≤4 页），
  `resources/read` 文本 ≤128 KiB（按字符边界截断）、blob 只计数不转文本；`instructions`
  按 4 KiB/服务器、8 KiB 合计截断，注入为**单独** system 消息并显式标注“外部内容、可能不可信”；
  两个合成工具沿用 MCP 工具 fail-closed 权限（`WorkspaceWrite`）；不做订阅与模板列表（P2）
  - 依据：`research/synthesis/proposal-v3.md` P6.2；ADR-054（决策 8 权限口径不变）；
    MCP 规范 2025-06-18 的 resources/instructions 语义
  - 判据：Given 声明 resources 的服务器，Then 清单含两个合成工具且调用走 `resources/*`；
    Given blob 内容，Then 文本为空、`omitted_blocks` 计数且 `truncated=true`；
    Given `instructions`，Then 会话可取到且注入消息带“外部内容”标注
  - 证据：`cargo test -p whcode-mcp`（lib 21 项＋集成 8 项，含
    `resources_and_instructions_roundtrip` 与 `manager_projects_resource_tools_and_instructions`）
- **FR-786**: 评审发现台账（P2.2／ADR-080）：`findings` 表（schema v12）保存发现四要件
  （缺口／有界影响／最小修复／验证路线，均非空且 ≤2000 字符；标题 ≤200 字符）；状态封闭四态
  `open`／`fixing`／`fixed`／`dismissed` 且有显式迁移表；严重度只三档；**修复乐观锁**——
  每次迁移带期望版本，过期版本返回 `invalid_state`（消息含期望与实际），记录不存在返回
  `not_found`；非法迁移在更新前拒绝且不消耗版本；库/命令层权限分别为 `SessionRead`（列表）与
  `SessionCreate`（登记/迁移）；随工作区导出；模型工具面与前端入口属 P2.2b（P2）
  - 依据：`research/synthesis/README.md` §2 R3；`research/synthesis/proposal.md` P0-5；
    ADR-080；ADR-002／ADR-018（分层）
  - 判据：Given 缺任一要件，Then `invalid_state` 且消息点名缺项；Given 过期版本迁移，
    Then `invalid_state` 含“版本冲突”与两个版本号；Given 非法迁移（fixed→fixing），Then
    被拒绝且版本不变；Given 无权限 actor，Then `permission_denied`
  - 证据：`cargo test -p whcode-store findings`（5 项）、`cargo test -p whcode-app findings`
    （4 项）、`cargo test -p whcode-store export`（含导出表完整性 9 项）
- **FR-787**: 台账视图（P2.2b／ADR-080）：TUI 与原生 GUI 新增“台账”视图，把会话待办
  （`TodoUpdated` 最近快照）、交付物（`DeliverablePresented` 聚合）与评审发现（`findings` 表
  按会话过滤）三节聚合为同一只读列表；行格式为“节 状态 正文”，节名由准备层按文本层解析，
  缺译时退回机器名而不猜测译文；三节各自有界（待办 ≤50、交付物 ≤200、发现 ≤20），任一来源
  失败写入摘要行（显式失败，不伪造空）；未选择会话时只给显式注记；CUI 无视图面（命令面
  承载同一数据），Web 经 `GET /api/ledger?session=` 提供同一聚合（T347）
  - 依据：FR-601（视图模型）／FR-771（待办）／FR-772（交付物）／FR-786（发现台账）；ADR-080；
    ADR-056（四端对等）
  - 判据：Given 会话含待办／交付物／发现各一，Then 台账三行且节名为当前语言；Given 未选择
    会话，Then 无行且摘要注明“未选择会话”；Given 会话不存在，Then 各来源报错进摘要且不 panic
  - 证据：`cargo test -p whcode-bin ledger_view`（1 项）、`cargo test -p whcode-app --lib view`、
    `cargo test -p whcode-web ledger`（1 项：三节聚合、正确的空、未知会话 404）
- **FR-788**: 出站 webhook 幂等投递（P6.4／ADR-079）：配置 `<workspace>/.whcode/webhooks.json`
  （显式 opt-in；端点 ≤8、每端点事件类型 ≤16、`batch` 1—50、`max_attempts` 1—5、
  `timeout_ms` 500—10000；只允许 `https`，回环主机允许 `http`；凭据只写环境变量名）。
  幂等键 `<endpoint>:<event_id>` 落 `webhook_deliveries`（schema v13），认领冲突即跳过，
  **重复执行不重复投递**；状态封闭三态 `claimed`／`delivered`／`failed`，可重试失败按
  `max_attempts` 有限重试，其余 4xx 永久失败一次到底；载荷白名单字段（`event_id`／
  `session_id`／`kind`／`seq`／`ts`／`payload`，`payload` 按 `redacted` 级脱敏）且 ≤32 KiB；
  命令面 `webhook status`（读）与 `webhook deliver`（写，默认 dry-run，`--yes` 执行）；
  未配置＝零端点＝零请求
  - 依据：`research/synthesis/proposal-v3.md` P6.4 与反建议表（拒绝“尽力而为”形态）；
    RFC 9110 §9.2.2；ADR-079；ADR-031（网络栈只在 `whcode-llm`）
  - 判据：Given 已投递事件再次执行投递，Then 0 条尝试（认领返回 `None`）；Given 可重试
    失败，Then 每次执行 `attempts + 1` 且达上限后该事件不再出现；Given 4xx 永久失败，
    Then `attempts` 直接置为上限；Given 未配置，Then `status` 报“未配置端点”且 `deliver`
    计划 0 条
  - 证据：`cargo test -p whcode-store webhooks`（7 项）、`cargo test -p whcode-app webhooks`
    （6 项）、`cargo test -p whcode-llm --features http webhook`（4 项）、
    `cargo test -p whcode-bin webhook`（3 项）
- **FR-789**: ACP automation-only 服务端（P6.3／ADR-081）：`whcode acp serve`（stdio 上的
  JSON-RPC 2.0，ACP v1）暴露 Agent 侧最小面——`initialize`（版本协商，只支持 1；能力最小集
  `loadSession:false`／prompt 全 false；`_meta` 显式声明 automation-only）、`session/new`
  （cwd 必须与绑定工作区一致；`mcpServers` 注入拒绝）、`session/prompt`（只接受 text 块；
  turn 终态后正文一次 `agent_message_chunk` 送达；工具信号实时映射 `tool_call`／
  `tool_call_update`；`stopReason` 只用 `cancelled`／`end_turn`，精确原因经 `_meta` 透传）、
  `session/cancel`（取消标记，原始请求以 `cancelled` 应答）。**审批口径**：规则决策
  （非交互配置＋shell 默认拒绝种子＋`approval_rules` 表），规则为 `ask` 时
  `approval_unavailable`（fail-closed），**`session/request_permission` 永不发出**；
  `session/load`／fs／terminal／elicitation／MCP 能力不实现并显式登记
  - 依据：proposal-v3 P6.3（“无人值守＝换一个可审计的决策者”）；ACP v1 一手规范
    （agentclientprotocol.com，2026-11-16 取读）；ADR-070（shell 审批）；ADR-071（stdio
    JSON-RPC 纪律）；ADR-081
  - 判据：Given 未初始化即调用，Then `-32600`；Given 非text 块或 `mcpServers` 注入，Then
    `-32602`；Given 规则未放行 shell，Then 工具以 `approval_unavailable` 失败且无
    `request_permission` 发出；Given 活跃 turn 中取消，Then 原始请求 `stopReason=cancelled`
  - 证据：`cargo test -p whcode-bin --bin whcode acp`（7 项，含两条端到端）、
    `frontend_parity_matrix_rows_match_registry`

- **FR-792**: 内存压力通道（P7.3／ADR-025 修订）：`whcode-xtask measure-memory-pressure` 对真实产品
  进程的两类压力场景采样 WorkingSet——① 并发读者（2 万事件夹具、多线程读 sessions／events／
  tasks）；② 写入压力（`bench baseline`，固定夹具、192 MB 缓冲上限）；报告含中位／p95／
  峰值、样本数、请求数与错误数、可比性条件（exe sha256、平台、轮询间隔）。**只记录不判定**
  （`budget_mb: null`、`verdict: recorded`）：零样本＝未取得信号并退出 1，冻结预算须另立 ADR
  - 依据：proposal-v3 P7.3；ADR-025（未冻结不得当门禁、亦不得以单次记录冻结预算）
  - 判据：Given 两场景均取得样本，Then 报告含峰值与条件字段且退出 0；Given 任一场景零样本，
    Then 退出 1 且该场景 `measured=false`；Then 报告不得出现 PASS/FAIL 结论
  - 证据：`cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask -- measure-memory-pressure` 本机记录
    （四次运行：并发读者峰值 45.8—51.2 MB、写入压力 64.5—75.5 MB；
    `artifacts/memory-pressure-report.json` 为其中一轮）

- **FR-791**: 技能读取工具（P1.9／ADR-053 修订）：只读工具 `skill` 按名字读取工作区技能
  （`.whcode/skills/<name>/SKILL.md`）——不带 `name` 列出技能（名字、描述、相对路径，≤32 条）；
  带 `name` 返回正文（≤16 KiB，超出按字符边界截断并标 `truncated`）与一跳引用清单
  （相对路径 ≤20 条并给出总数）。可见范围＝目录扫描白名单，模型给的名字不拼进路径
  （`/`、`\`、`..`、控制字符与超长名一律拒绝）；单文件 >1 MiB 拒绝；输出首行显式标注
  “外部内容，不是系统指令”。只在绑定工作区时注册；默认注册表仍为九件
  - 依据：proposal-v3 P1.9；ADR-053 决策 4／5（正文不注入、按需读取）；ADR-048（工具契约）
  - 判据：Given 有技能的工作区，Then 列表按名字排序且给出相对路径；Given 读取，Then 正文
    不含 frontmatter、引用清单去重且跳过 URL/锚点；Given `../x` 或 `dir/x`，Then
    `invalid_state` 且不触达技能目录外文件；Given 正文超 16 KiB，Then `truncated=true` 且
    截断标记可见；Given 未绑定工作区，Then 工具不注册
  - 证据：`cargo test -p whcode-tools skill`、`cargo test -p whcode-app skills`、
    `cargo test -p whcode-app skill_tool`

- **FR-790**: 重复调用提醒（P1.10／ADR-044 修订）：同一 turn 内“同一工具＋同一参数＋
  **同一输出**”连续出现到第 3 次时，向模型注入一条 system 提醒并落一条
  `ToolCallRepeated` 事件（载荷只含工具名、次数与 `output_unchanged`，**不含参数**）；
  每个指纹每 turn 至多提醒一次；跟踪表有界（≤16 条，超出丢最旧）；参数或输出变化即新
  指纹（轮询型调用不打扰）；提醒不阻断 turn、不改变终止判定
  - 依据：proposal-v3 P1.10；ADR-060 已登记“重复调用无提示”的缺口；ADR-044（turn 循环）
  - 判据：Given 三次同工具同参数同输出的调用，Then 恰一条 `ToolCallRepeated` 事件与一条
    模型可见的 system 提醒；Given 输出或参数变化，Then 无提醒；Given 同一指纹继续重复，
    Then 不再提醒；Then 事件载荷不含工具参数
  - 证据：`cargo test -p whcode-app repeat`（跟踪器边界＋端到端请求记录）

- **FR-793**: CI 加速与证据节奏（P7.4／ADR-082）：五平台矩阵的运行时延由结构性取舍压下来，
  判据不降级——① 同一 workflow＋ref＋事件的新运行取消旧运行（被取消的运行不算绿、不得作
  证据引用）；② 工具有界缓存（LLVM 系列工具链归档 191 MB、DuckDB 预编译载荷 50 MB、
  Cargo registry 与 target），键绑定版本／`Cargo.lock`＋`rust-toolchain.toml`，SHA256 与
  字节数校验逐次照跑；③ `extreme_scale`（1M 事件夹具）移出 push 路径，由每周 schedule 与
  手动 dispatch 的专项 job 覆盖 amd64＋ARM64；④ 纯文档推送（`docs/`、`specs/`、
  `artifacts/`、`i18n/`、根级 `*.md`）不重建五平台产物，改跑文档门禁专项；⑤ NetBSD 移出
  push，改由 schedule／dispatch 专项覆盖（仍只作平台证据）
  - 依据：2026-11-16 用户请求“CI 有没有加速方案？目前太慢了”与“A+B+C+E+F 全上”批准；
    ADR-037（CI 唯一验收入口）、ADR-013（FreeBSD 硬门禁与 BSD 证据身份）、ADR-025（测量口径）
  - 判据：Given 连续两次 push，Then 前一次运行被取消（`cancelled`，不得引用为绿）；Given
    推送含 `crates/**` 等代码路径，Then 五平台矩阵照常运行；Given 只改文档，Then 只跑
    docs-gates 且 EOL／文风／知难行易／ADR 限制／标准基线／计数／追溯／i18n／工作流／
    action 门禁全绿；Given 周 schedule 或 dispatch(`extreme=true`)，Then extreme-scale 的
    amd64＋ARM64 两项运行并上传证据；Given schedule 或 dispatch(`netbsd=true`)，Then
    NetBSD 专项运行；Then 平台矩阵不再含 netbsd 项
  - 证据：`.github/workflows/platform-verification.yml`（concurrency／triage／docs-gates／
    extreme-scale／netbsd）、`.github/scripts/action-versions.json`（`actions/cache` v6.1.0）、
    `whcode-xtask workflows` 与 `whcode-xtask check-actions` 通过；CI run 回填见 Check 456—461

- **FR-794**: 学习捕获与干预台账（P2.4／ADR-084）：发现的复发可归因、可计数，改进以四要件
  登记且结论由计数自动判定——① `findings` 增加 `pattern`（≤200 字符模式归类）、
  `recurrence_count`（仅 `fixed` 状态可登记复发，状态回 `open`、计数 +1、不传模式保留既有
  归类）、`dismiss_reason`（`dismissed` 迁移必须带封闭原因码 `by-design`／`superseded`／
  `duplicate`／`cost`／`wontfix`，其余迁移携带即拒绝）；② 新表 `interventions` 四要件
  （`pattern`／`action`／`expected_effect`／`verification`，各 ≤2000 字符）登记干预，
  `recurrences_before` 取该模式当前复发总和；③ `conclude` 由 store 重算
  `recurrences_after`，与基线相等判 `effective`、否则 `not_effective`，人工不得指定结论，
  结论为终态；④ 台账视图由三节扩为四节（待办／交付物／发现／干预），TUI／GUI／Web 同源，
  单节失败进 `errors` 且其余节照常返回
  - 依据：2026-11-17 用户指令（P2.4 在途实现的收口与台账回填）；ADR-080（发现台账四要件）、
    ADR-018（SQL 只在 store）、ADR-036（任意文本列保持 `TEXT`）
  - 判据：Given `open` 状态的发现，Then 登记复发被拒绝（仅 `fixed` 可登记）；Given
    `dismissed` 迁移不带原因码，Then 拒绝且消息列出允许值；Given 干预登记后窗口内无新复发，
    Then 结论为 `effective` 且 `recurrences_after` 等于基线；Given 窗口内有新复发，Then 结论
    为 `not_effective`；Given 库内出现未知状态、未知原因码或负计数，Then 读取按
    `ParseError` 报错
  - 证据：`crates/whcode-store/migrations/0014_learning_capture.sql`、
    `crates/whcode-store/src/interventions.rs`、`crates/whcode-store/src/findings.rs`、
    `crates/whcode-app/src/interventions.rs`、`crates/whcode-web/src/api.rs`（`/api/ledger`
    第四节）；Check 466


- **FR-795**: 任务执行三阶段充分性计算（P7.5／ADR-085）：要求—检查点—手段三元组在可判定
  片段上被程序判定，反例阻断或留档——① 执行前（计划模式退出审批通过后）以当前任务标题为
  要求、验收条件为检查点、工具注册表为手段计算；有反例即拒绝退出（`error_code` 为
  `sufficiency_incomplete`），计算过程失败按 fail-closed 处理，不把“查不了”当放行；
  ② 执行中每 8 轮（`MID_AUDIT_INTERVAL_TURNS`）与 turn 收口各重算一次，只记录不阻断，
  写入失败落 `PersistenceError`；③ 报告持久化（`coherence_runs`，反例明细为 VARIANT），
  会话无未完成任务时返回空（正确的空）而非“通过”；④ 语义充分性（意图与方案质量）恒为
  `unknown`，不算通过也不算失败，由用户确认；只读视图经 Web `GET /api/coherence?session=`，
  TUI／GUI 登记为预留，CUI 无视图面
  - 依据：2026-11-17 用户指令（要求—目的—手段的数理逻辑充分性须在执行前计算、执行中独立
    审计、结束再算一遍；形式化审计接入 WHCode 内部流程）；ADR-085；ADR-010（权限面）；
    ADR-018（SQL 只在 store）；ADR-036（JSON 语义列用 VARIANT）
  - 判据：Given 当前任务验收条件为空，Then 计划模式退出被拒绝且 `PlanModeChanged` 不落、
    `coherence_runs` 有 `pre` 报告；Given 三元组齐备，Then 退出成功且 turn 收口落 `end`
    报告；Given 会话无未完成任务，Then 不阻断且 `GET /api/coherence` 返回 `report: null`；
    Given 显式传入未注册手段，Then 反例明细含 `SFR-07`；Given 审计读写失败，Then 退出按
    fail-closed 处理并给出 `coherence_audit_failed`
  - 证据：`crates/whcode-domain/src/coherence.rs`、`crates/whcode-store/src/coherence.rs`、
    `crates/whcode-store/migrations/0015_coherence_runs.sql`、`crates/whcode-app/src/coherence.rs`、
    `crates/whcode-app/src/turn.rs`（计划模式退出前置与收口）、`crates/whcode-web/src/api.rs`
    （`/api/coherence`）、`whcode-app::surface`（`view.coherence`）；Check 469—470


- **FR-796**: TUI 对话流（ADR-087）：`ViewId::Chat` 视图从占位升级为真对话界面——
  ① Composer 单行输入（剖面名 `P` 键可改，空取注册表首项；Enter 提交）；② turn 经
  `run_streaming` 在后台线程执行（无常驻线程，随 turn 终止而终止），流式 delta 原位
  追加渲染，完成后正文以 turn 结果全量替换（delta 通道有损、完成保达）；③ 工具卡由
  `TurnSignal` 驱动渲染（无信号即无卡，不伪造；写类工具因 TUI v1 无交互审批卡按
  `approval_unavailable` 结构化失败并如实显示 failed 卡——与 GUI 的登记差异）；
  ④ Esc 运行中取消（确定性 request_id 预生成并传入 turn，取消行如实标注）；⑤ 历史
  回放经 `conversation_tail`（进入视图与收口后刷新，turn 运行期间不触库）；
  ⑥ 提交门控四类结构化拒绝（无执行器／无会话／空提示词／运行中）；⑦ 行缓冲有界
  （超限丢最旧并登记）；⑧ 十三套语言目录同批可用
  - 依据：2026-11-18 用户指令“先把 UI 做好”（选项确认落 TUI 对话流）；ADR-087；
    ADR-056（GUI Phase 2 线程模型同源）；ADR-032（TUI LLM 接线）；
    `artifacts/fieldtest-2026-11-17.md`（四端对话形态实测背景）
  - 判据：Given 提交提示词且执行器可用，Then transcript 依序出现轮头／用户行／流式
    正文／轮尾且正文与 turn 结果一致；Given 运行中按 Esc，Then 取消到达执行器且终止行
    标注取消；Given 无执行器／无选中会话／空提示词／已在运行中提交，Then 结构化拒绝且
    不产生请求；Given 工具信号到达，Then 卡片按 `describe` 渲染；Given 历史非空，
    Then 进入视图回放至多 50 条
  - 证据：`crates/whcode-tui/src/lib.rs`（Chat 状态机与通道）、`crates/whcode-tui/src/render.rs`
    （Chat 行渲染）、`crates/whcode-bin/src/llm_provider.rs`（`run_streaming` 适配）、
    `crates/whcode-app/src/llm.rs`（`generate_request_id` 转 pub）；Check 472—475


- **FR-797**: 真实供应商工具调用端到端（P0，ADR-088）：四族线协议适配器解析并累积
  模型工具调用帧（OpenAI `delta.tool_calls` 分片、Anthropic `tool_use`＋
  `input_json_delta`、Gemini `functionCall` 整体——无调用 ID 以函数名合成、Ollama
  `message.tool_calls`），终结 chunk 整体交付；请求侧按协议装配工具结果回传
  （OpenAI/Ollama/Cohere `role:"tool"+tool_call_id`、Anthropic `tool_result` 块、
  Gemini `functionResponse` parts，相邻同角色合并）；turn 循环 assistant 回填携带
  本步工具调用、结果回填携带关联 ID；OpenAI 族以真实供应商端到端取证（工具事件、
  真实输出、integrity_gaps=0），Anthropic/Gemini/Ollama 以单元级取证并显式登记
  （tools 参数格式转换于 2026-11-21 由 T404 补齐：Anthropic `input_schema`／Gemini
  `functionDeclarations`，单元级取证；未接真实供应商，见 ADR-088 修订记录）；跨轮工具链路持久化为 T389
  显式边界
  - 依据：`artifacts/fieldtest-2026-11-17.md`（P0 断链实证，2026-11-17 用户质询
    “功能几乎未实现”的判定基础）；ADR-088；ADR-044（turn 编排）／ADR-048（工具系统）
  - 判据：Given 真实模型声明 read_file 调用，Then 事件流出现 ToolCallStarted/Finished
    且续答引用真实文件内容（integrity_gaps=0）；Given 跨帧分片，Then arguments 拼接
    无损且终结 chunk 单次交付；Given assistant 携带工具调用与 tool 结果成对，
    Then 请求体按协议形状序列化；Given 不完整调用（缺 id/name），Then 丢弃不伪造
  - 证据：`crates/whcode-llm/src/http/protocols.rs`（解码与请求装配）、
    `crates/whcode-llm/src/http/chunks.rs`（跨帧累积）、`crates/whcode-llm/src/provider.rs`
    （LlmMessage 扩展）、`crates/whcode-app/src/turn.rs`（回填接线）、
    `artifacts/fieldtest2-2026-11-19.md`（真模型 e2e）；Check 478—479


- **FR-798**: CUI 写类工具逐次显式授权（P1，ADR-090）：`llm run --approve <范围>`
  （`workspace-write`／`process`，逗号分隔）授权范围内写类工具经审批闸门 Allow
  （`run_turn_with_approval` 替换 `run_turn`，审计照常落表）；未授权范围 Ask＋无应答者
  fail-closed（默认拒绝不变，行为与现状逐字一致）；shell 双闸门不变（`--approve process`
  仅在 `.whcode/shell.json` 白名单命中时 Allow）；未知范围结构化拒绝；授权为调用级
  显式动作，不落持久化授权状态（持久化配置登记为后续可选）
  - 依据：ADR-090（2026-11-19 用户对“P1 写类工具 CLI 审批装配”方向的批准）；
    字段测试②（读链路已通、写链路 CUI 不可达的实证背景）；ADR-070（shell 双闸门）；
    ADR-064（审批 broker 四态）
  - 判据：Given `--approve workspace-write` 且模型声明 write_file，Then 文件真实产生
    且审批决策落审计（Allow 也留痕——此前无闸门即无审计）；Given 无 `--approve`，
    Then 行为与现状逐字一致（无闸门＝写直接执行、无审计——**不是** fail-closed，
    前提修正见 ADR-090 修订记录）；Given 未知范围值，Then 结构化拒绝；Given
    `--approve process` 而无 shell.json 白名单，Then shell 仍 Ask→unavailable
  - 证据：`crates/whcode-cui/src/cli.rs`（`--approve` 参数）、
    `crates/whcode-bin/src/cui_dispatch.rs`（授权策略构造与闸门接线）、
    `artifacts/fieldtest3-2026-11-19.md`（写链路 e2e）；Check 481

- **FR-799**: GUI 读面排除理由码收敛（P1，ADR-091）：`events.show`、
  `spec.validate`、`spec.analyze`、`spec.converge` 四个 Read 面在 GUI 端由
  `gui_read_only_v1` 排除翻转为已实现（该理由码适用范围修订为仅 Write／Destructive 面）。
  GUI 提供事件详情（`e` 键，经 `ViewSource::event_detail`）与 Spec 门禁摘要
  （`v`／`z`／`o` 键，经 `ViewSource::spec_gate_summary`），复用 TUI 同语义读接口；
  详情与摘要文本各有界（200 字符上限），无数据源或读取失败时显式说明，不伪造空结果；
  不引入周期定时器或常驻线程（FR-714）
  - 依据：ADR-091（2026-11-21 用户“全部批准，立刻开发”）；判定报告
    `artifacts/gui-web-parity-assessment-2026-11-21.md`（16 面分类）；ADR-032 理由码全表；
    ADR-089（spec.* 只读计算口径）；FR-619—621（四端对等五维）
  - 判据：Given GUI 事件视图选中事件并按 `e`，Then 显示与 CUI `events show` 同脱敏口径
    的详情摘要；Given Spec 视图按 `v`／`z`／`o`，Then 显示与 TUI 同门禁口径的校验／分析／
    收敛摘要；Given 数据源不支持或读取失败，Then 显示结构化说明且不伪造数据；
    Given 文本超 200 字符，Then 截断并注明；四端对等契约测试全绿
  - 证据：`crates/whcode-gui/src`（State 有界字段与键位）、
    `crates/whcode-app/src/surface.rs`（4 行 GUI 状态翻转）、
    `tests/contract/test_frontend_parity.rs`（矩阵逐行一致）；Check 484—485

- **FR-800**: 应用族剩余 12 面对齐（P1，ADR-092）：Web 已实现而 GUI 标“部分”的
  12 面按风险分级收敛或正名——`view.changes` 的显式刷新（`r` 键）由排除正名为已实现
  （FR-714 仍禁周期定时器）；`spec.next`／`spec.force-advance` 复用既有命令门面入 GUI；
  runtime 六面经 `ViewSource` 读接口＋GUI 第 11 视图与 `FrontendCommand` 三变体收敛；
  `settings.rules.write`／`events.export` 经命令门面新增变体入 GUI；
  `settings.cert.read`／`settings.cert.write` 重审 ADR-040 决策 4 后入 GUI 证书设置面。
  全部写面经 `whcode-app::commands` 门面与 `Capability` 判定，不新增绕过路径；
  不触碰 ADR-026 原生铁律与 ADR-027 资源预算
  - 依据：ADR-092；判定报告 `artifacts/gui-web-parity-assessment-2026-11-21.md`；
    ADR-032／056／089／091；FR-619—621；ADR-026／027
  - 判据：每面有真实前端锚点与正向／失败路径测试；四端对等矩阵逐行一致；
    GUI 资源不超 ADR-027 预算；证书写面降档须确认并写审计；运行时安装不联网
  - 证据：`crates/whcode-app/src/commands.rs`、`crates/whcode-app/src/view_source.rs`、
    `crates/whcode-gui/src`、`tests/contract/test_frontend_parity.rs`；Check 487

- **FR-801**: DB 连接线程预算收敛（P1，ADR-093，ADR-042 A′ 路径）：DuckDB 连接的
  `threads`／`async_threads` 默认值由 `min(4, 可用并行度)` 收敛为 1，使 GUI 空闲线程
  从 28 降至 ≤24、满足 FR-712／ADR-027 硬预算；`resources::thread_budget` 与
  `whcode-runtime::worker` 的并发上限不变；基准夹具与产品装配同口径（ADR-025 决策 2）；
  改动后须同夹具复测 NFR-210 吞吐 ≥2000 条/秒，不达标即回退，不放宽预算、不伪造达标
  - 依据：ADR-093；ADR-042 结论 2 的 A′ 路径；ADR-025 夹具纪律；FR-712／NFR-210；
    改动前基线 `artifacts/adr093-baseline-before.json`（吞吐中位 4123.3/s）
  - 判据：Given GUI 空闲（1200×800，10 s），Then 线程 ≤24、句柄 ≤256、RSS ≤96 MB；
    Given `whcode bench baseline --repeat 3`，Then 吞吐中位 ≥2000 条/秒；
    Given 用户显式配置 `db.threads`，Then 该值透传不被常量覆盖；runtime worker 并发不变
  - 证据：`crates/whcode-bin/src/config.rs`（DB 专用常量）、`workspace.rs`（连接参数）、
    `crates/whcode-bin/src/bench.rs`（夹具同步）、改动前后基线与 GUI 资源报告；Check 488

- **FR-802**: 状态快照三字段真实数据（P1，ADR-094）：`contracts/state-snapshot.md` §2
  声明的 `context`／`llm`／`runtimes` 三字段由占位改为同源派生真实数据——`context`
  经 `history_messages` 与 `estimate_tokens` 计算预算/估算 token/截断原因；`llm`
  从 `events` 的 `request_id` 与 `TurnStarted`/`TurnFinished` 派生请求 ID/状态/耗时；
  `runtimes` 从 `whcode-runtime::inventory` 与 `runtime_state` 派生启用状态与能力等级；
  不新增配置、不改 `build_snapshot` 签名、不引入写操作，四端经同一函数自动同源（V-207）
  - 依据：ADR-094；`contracts/state-snapshot.md` §2；FR-314／V-207；ADR-003/005
  - 判据：Given 会话有历史消息，Then context.estimated_tokens 与预算/截断语义一致；
    Given TurnStarted 无 TurnFinished，Then llm.state=streaming；配对后 completed；
    Given 任一运行时，Then runtimes 含启用状态与能力等级；四端读取同一快照值
  - 证据：`crates/whcode-app/src/snapshot.rs`（三派生函数与单测）；Check 489

- **FR-803**: 审批规则随工作区导出/导入（P1，ADR-095，ADR-080 §6 缺口收口）：
  `approval_rules` 纳入 `EXPORT_TABLES` 与 `TABLE_KEY_COLUMNS`，备份与迁移不再静默丢失
  审批规则；新增 `OPTIONAL_TABLES` 兼容机制——旧导出文件缺该表时按无规则导入（不报错），
  既有表缺失仍拒绝；不递增导出格式版本、不改导入冲突语义（V-106）
  - 依据：ADR-095；ADR-080 §6；V-106；导出格式 v1
  - 判据：Given 含审批规则的工作区导出再导入，Then 规则逐条保留；Given 旧文件缺该表，
    Then 导入成功且规则为空（如实）；Given 旧文件缺既有表，Then 拒绝并指明表名
  - 证据：`crates/whcode-store/src/export.rs`（清单、`OPTIONAL_TABLES`、三处兼容分支、
    两个新测试）；Check 490

- **FR-804**: serve loop 测试线程有序停止（P1，ADR-096，A2 根因修复）：测试基建创建的
  `serve-loop-test` 线程此前丢弃 `JoinHandle`、`serve_loop` 无限循环，进程退出时与
  DuckDB 静态注册表析构竞争致 SIGSEGV；`serve_loop` 增可选 `shutdown` 信号（生产传
  `None`，语义不变），`TestServer`／`TlsTestServer` 在 `Drop` 中置位并 join
  - 依据：ADR-096；A2（`docs/guides/long-line-plan.md`）；NFR-211；ADR-037
  - 判据：Given 任一使用测试服务器的用例结束，Then 服务线程已退出并被 join（无泄漏）；
    Given 生产装配，Then `serve_loop` 传 `None`、无限循环语义不变；Given 修复后
    FreeBSD CI，Then `platform-freebsd` 绿且 core 栈顶不再为 `serve-loop-test`
  - 证据：`crates/whcode-bin/src/serve.rs`（可选信号、`Drop`、`Deref`）、
    `local/a2-diag-45028018422/core-bt.txt`（根因）、serve 测试 40 通过；Check 491

- **FR-805**: 准入工具清单按步重算（P1，ADR-097）：turn 内每一步的 `tools` 反映当步真实
  可用工具——MCP 会话失效（`is_broken()`）后其工具自本步起不再投影，并以 system 消息
  告示一次；内置工具清单按 turn 开始时的注册表快照；不新增主动探测、不做披露分级、
  不改审批语义
  - 依据：ADR-097；ADR-044／048／054；`research/dsh-comparison` 2026-11-23 跨书交叉
  - 判据：Given 某 MCP 服务器在步 N 调用失败置 broken，Then 步 N+1 的 tools 不含其工具
    且有一条告示；Given 无 MCP 配置，Then 清单与改动前一致（正确的空）；Given 多服务器，
    Then 仅失效者的工具被摘除
  - 证据：`crates/whcode-mcp/src/manager.rs`（清单过滤、`broken_servers()`）、
    `crates/whcode-app/src/turn.rs`（每步重算与告示）、单测
    `tool_manifest_skips_broken_servers`；Check 492

- **FR-806**: 上下文组成分解（P2，ADR-098）：快照 `context.breakdown` 给出
  `compact_summary`／`conversation`（两者之和严格等于 `estimated_tokens`）与
  `tool_schemas`（默认九件注册表估算，标注近似）；**system 提示不落 messages 表
  （`turn.rs:214` 过滤），不在分解内，须在 note 显式标注**，不得伪造该分类
  - 依据：ADR-098；ADR-094；`contracts/state-snapshot.md` §2；
    `research/zcode-comparison` 的 Context Composition
  - 判据：Given 会话有摘要与对话，Then 两类之和 == estimated_tokens；Given 任一快照，
    Then breakdown.note 同时说明工具侧近似与 system 未覆盖；Given 旧读者，Then 忽略新键不报错
  - 证据：`crates/whcode-app/src/snapshot.rs`（分类累加、默认注册表估算）、单测
    `snapshot_context_breakdown_sums_to_total`；Check 493

- **FR-807**: 会话全文检索（P2，ADR-099，用户批准且明确体积不设限）：fts 扩展随包分发
  （`whcode-dev` 下载并按 sha256 校验），离线 `LOAD`；`search_messages_ranked` 在扩展
  可用时按 `match_bm25` 排序，否则**回退**子串检索并返回 `ranked=false`；索引以
  `fts_index_meta`（schema v17）记录时效，无新消息时零成本跳过重建
  - 依据：ADR-099；ADR-076（FTS 延后项收口）；`research/dsh-comparison` 域 L
  - 判据：Given 扩展就位，Then `fts_available=true`、索引可建、相关度排序生效；
    Given 扩展缺失，Then 检索仍可用且 `ranked=false`（不报错、不冒充排序）；
    Given 无新消息，Then 不重建索引（meta 戳记相等即跳过）
  - 证据：`crates/whcode-store/src/search.rs`（`fts_available`／`ensure_fts_index`／
    `search_messages_ranked`）、迁移 0017、`crates/whcode-dev`（扩展分发）；
    Check 494

- **FR-808**: turn 中途投喂（P2，ADR-100）：用户可在 turn 执行中追加至多一条消息，在下一步
  开始前生效；投喂经有界队列（容量 `STEER_QUEUE_CAPACITY=4`），空文本或队列满时显式拒绝
  （不阻塞、不丢弃已有），不新增线程、不跨 turn 保留；追加内容以 `[用户在执行中追加]` 前缀
  进入模型历史并由 `TurnPersister` 下次 flush 落表；`SteerAccepted` 事件为 log-only，只承载
  步号与字符数，不含正文
  - 依据：ADR-100；`research/dsh-comparison/domain-A-agent-core-loop.md` §4.4（只取 steer，
    不复制四档与 pre-step 钩子）
  - 判据：Given 无投喂，Then 每步不产生 SteerAccepted 事件（正确的空）；Given 队列有一条，
    Then 下一步 messages 追加前缀消息且事件含 step 与 text_chars；Given 队列满或空文本，
    Then send 返回 invalid_state 且已有消息不丢；Given 事件导出，Then 不含投喂正文
  - 证据：`crates/whcode-app/src/turn.rs`（`SteerHandle`／主循环 drain）、
    `crates/whcode-domain/src/event.rs`（`SteerAccepted`）；Check 498


- **FR-771**: 会话待办工具：模型可整表替换本会话待办清单（`pending`／`in_progress`／
  `completed` 三态，条目无 id 与优先级），清单以 `TodoUpdated` 事件持久化（log-only，
  成功调用才落、失败不落），条目数与单条长度有常量上限且超限拒绝不截断；待办与 SDD 任务
  账本硬隔离（不写 `tasks`、不进入门禁与验收、不参与概览聚合）；读取面取最近一次快照
  （P2；ADR-048 修订／P4.6）

- **FR-770**: 事件三态分类视图：导出/查询的事件逐条标注在模型上下文中的状态（`current`／
  `shadowed`／`log_only`），判定复用模型历史派生函数（同一 fold surface）与消息孪生关系，
  不在库内新增状态列；分页有界、三值计数与页内事件数相等；Web 与 CUI 经同一导出同源获得
  （P2；ADR-066／P3.2）

**Spec Kit / SDD 工作流（§4.3）**

- **FR-301**: 初始化工作区时创建或导入 Constitution，并记录版本与变更审计（P0）
- **FR-302**: 每个阶段定义允许输入、必需产物、校验器和成功/失败转换（P0）
- **FR-303**: 默认产物保留可读 Markdown；应用内部解析为版本化结构（P0）
- **FR-304**: 每条需求有稳定 ID；每条任务有稳定 ID、验收条件、依赖和需求引用（P0）
- **FR-305**: Plan 关键决策可追溯至需求；任务可追溯至需求和计划决策（P0）
- **FR-306**: Analyze 检出遗漏需求、孤儿任务、无效引用、循环依赖和覆盖不足（P0）
- **FR-307**: 高优先级未解决澄清项阻止 Plan；引用或覆盖检查失败阻止 Implement（P0）
- **FR-308**: 每次阶段转换均由应用服务校验；仅提示词要求不构成门禁（P0）
- **FR-309**: 解析失败可自动纠偏重试，默认最多 2 次；仍失败标记 blocked 并保留错误与原始产物（P0）
- **FR-310**: Converge 对每条验收条件记录 pass/fail/not_tested/not_applicable 并附证据引用（P0）
- **FR-311**: 失败或未测试的验收条件不得使任务静默变为完成；必须产生差异报告或阻塞原因（P0）
- **FR-312**: 人工强制放行必须记录 actor、reason、跳过的门禁、相关产物版本和时间戳（P0）
- **FR-313**: 每次模型调用显式注入当前阶段角色和允许操作；角色由状态机提供（P0）
- **FR-314**: TUI、CUI、Web 显示同一份阶段状态、门禁结果和产物版本（P0）

**长程任务、检查点与恢复（§4.4）**

- **FR-401**: 任务步骤支持持久化进度、依赖关系、重试计数和恢复状态（P0）
- **FR-402**: 检查点以增量状态差分和引用为主，避免每步复制完整历史（P0）
- **FR-403**: 任务状态变化、关键事件和检查点引用必须在同一数据库事务内提交（P0）
- **FR-404**: 恢复时加载检查点引用的元数据、产物与上下文游标；完整历史按需读取（P0）
- **FR-405**: 定时、按步骤和危险操作前可触发检查点；间隔与保留数量可配置（P0）
- **FR-406**: 子任务支持依赖图；并行调度为 P1，须在状态和写入一致性测试通过后实现（P1）[polarity=conditional；延后能力，验收判据为“前置条件未满足时不得声称已交付”，见 Check 172]
- **FR-407**: 提供轮询兜底；轮询只读快照，不独占或阻塞写者服务（P0）
- **FR-408**: 单个可重试任务失败不得使整个会话丢失；不可恢复错误向上传播（P0）
- **FR-409**: 子进程被终止/超时/主进程崩溃时，记录终止原因、退出状态、stderr 尾部和执行状态（P0）
- **FR-410**: 恢复协议必须处理外部副作用不确定的情况；不能判断时标记 unknown 并要求核对、幂等重试或人工决策（P0）

**数据库与清理（§4.5）**

- **FR-501**: 提供版本化 schema 与可重复执行的迁移机制（P0）
- **FR-502**: 提供有界写入队列、幂等键、批量提交与写入结果确认（P0）
- **FR-503**: 批量提交按行数上限或时间上限先到者触发；初始基线 500 行或 50 ms，须由 M0/M1 基准校准（P0）
- **FR-504**: 历史查询使用稳定排序键和游标分页，不以大 OFFSET 作为默认长历史分页路径（P0）
- **FR-505**: 历史注入必须使用有界迭代；达到字符、token 或时间预算后停止并返回截断原因（P0）
- **FR-506**: 高频概览使用显式维护的预聚合表；更新延迟和一致性语义必须可测（P0）
- **FR-507**: 提供数据库统计、查询计划分析、WAL 状态和写者队列监控（P0）
- **FR-508**: 提供会话归档、按时间清理、TTL 和导出/导入能力（P0）
- **FR-509**: 清理操作必须有预览、确认、审计和活跃会话保护机制（P0）
- **FR-510**: 数据库维护记录清理前后文件大小、WAL、已用块与可用块；不承诺 VACUUM 一定释放文件空间（P0）
- **FR-511**: 只有经基准证明有收益时，才启用额外缓存、分区、分库或更复杂的物化结构（P1）

**TUI、CUI、Web 与 SSH（§4.6）**

- **FR-601**: TUI 包含会话、任务、上下文、事件、Spec 状态和 diff 预览（P0）
- **FR-602**: CUI 提供稳定命令、明确退出码和版本化 JSON 输出（P0）
- **FR-603**: Web 通过 HTTP API / WebSocket 访问同一应用服务，前端状态由同一事件流驱动（P0）
- **FR-604**: 三端命令校验、权限、阶段门禁和业务结果必须一致（P0）
- **FR-605**: 任一端产生的更改须在其他在线端可见；断线端可从持久化游标补齐事件（P0）
- **FR-606**: Web 默认监听 127.0.0.1；对外监听必须显式启用身份验证、Origin 检查和安全配置（P0）。自本变更起 `serve --web` 默认使用内置 TLS 证书；关闭 TLS 必须显式 `--tls off` 或入站档位 `off`；TLS 不替代认证（2026-10-25 修订：见 FR-626／FR-627 与 ADR-040）
- **FR-607**: SSH 服务端在 FreeBSD/NetBSD 上提供公钥认证、会话隔离、终端尺寸变化和安全退出；OpenBSD/DragonFly BSD 由内置 SSH 客户端控制（见 FR-611）（P0）
- **FR-608**: SSH 默认提供受限的 WHCode 交互入口，不默认授予任意系统 Shell（P0）
- **FR-609**: Web UI 提供会话、任务、历史、追踪、SDD、清理与运行时的业务操作；不经 PTY 模拟 TUI（P0）
- **FR-610**: 三端共用功能能力矩阵；新能力的 API、CLI 行为、权限与测试必须同 PR 定义（P0）
- **FR-611**: 系统必须提供内置 SSH 客户端，连接 OpenBSD 与 DragonFly BSD 目标、执行受限命令并取回输出；单次执行必须有超时与输出上限，并按 ADR-007 的“意图—执行—登记”流程登记外部操作（P1；理由：它服务于 ADR-011 的平台承诺修订，不阻塞首个可用版本）
  - 安全边界：仅公钥认证；受限入口（命令白名单或受限子系统）；不继承本地敏感环境；输出有界并在超限时标记截断；超时即终止并记录原因；每次外部执行前登记意图、结束后登记结果；默认不提供任意 Shell

**显示适配与资源纪律（2026-10-21 新增需求，交付归属 M5/M6）**

- **FR-612**: TUI 必须提供三套渲染主题：A 屏（AMOLED/OLED）夜间模式使用**纯黑背景**（RGB 0,0,0——仅纯黑可完全关断 OLED 像素，深灰仍耗电）；墨水屏日间模式使用**纯白背景黑字**（白底黑字残影最小）；墨水屏夜间模式使用**纯黑背景白字**。主题经配置选择，禁止硬编码单一配色（P1）
  - 依据：OLED 纯黑像素功耗趋近 0、深灰（如 RGB 20,20,20）省电效果大减；e-ink 黑→白转换残影比白→黑更重，白底黑字最优
- **FR-613**: 渲染路径必须以降低内存与 CPU 占用为第一原则：TUI 只允许事件驱动与脏标记重绘，禁止周期性全量重绘；Web 前端（M6）必须尊重系统 `prefers-reduced-motion` 并提供动效总开关，能由 GPU 合成承担的效果（transform/opacity）交给 GPU，不能安全交给 GPU 的动效一律默认关闭（P1）
  - 终端应用的绘制由终端模拟器完成，WHCode 不直接调用 GPU；本条对 TUI 的约束是“减少无效重绘”，对 Web 的约束是“CSS 合成层友好 + 动效可关”
- **FR-614**: 资源占用不得随会话数量线性叠加固定开销：会话创建禁止预分配固定大缓冲；连接、读取缓冲与渲染状态按需创建并复用；空闲会话可被可配置的驻留策略卸载（仅保留元数据与游标，与 FR-102 一致）；卸载与唤醒行为必须可查询且不丢失已确认事件。安全前提：卸载策略不得绕过权限检查，缓冲复用不得跨会话泄漏内容（P1）
- **FR-615**: 面向用户的界面文本（CUI 输出、TUI 文案、错误消息、帮助）必须同时支持简体中文与英语，默认随系统区域自动选择，可用配置强制覆盖；必须为其他语言预留 **gettext PO 文件**翻译接口（`i18n/` 资源目录 + 运行时加载 + zh-CN→en 回退链）；文本渲染层不得假设从左到右书写，为阿拉伯语等 RTL 语言预留双向文本处理接口（P1；依据：GNU gettext 已原生支持 Rust 字符串提取与格式校验）
  - 交付边界：M2 起新增用户可见文本必须经文本层而非硬编码字面量；PO 接口在 M5 完整交付
- **FR-616**: 工作进度必须全链路可查询、不遮掩：现有事件体系（FR-201）扩展传输层进度事件——网络连接建立/断开、重连尝试、按连接的字节收发计数、请求往返时延、断连原因码——均作为可查询事件或指标暴露（CUI JSON 可导出）；任何“后台进行中”的状态不得只以完成度百分比呈现而隐藏阶段明细（P1；交付归属：M3 随 LLM Provider、M7 随 SSH）
- **FR-617**: GUI 在窗口最小化或不可见时不得执行任何 GUI 工作：暂停绘制、动画与前端轮询，恢复时先取状态快照再**单次全量重绘**（禁止逐帧追赶）；不可见判定以 Page Visibility API 为主、焦点事件为辅，恢复须去抖 ≥250 ms。图形稳定性要求：不假设 GPU 可用（先探测、失败降级）、动画只用 `transform`/`opacity`、`will-change` 按需且用后撤销、渲染上下文挂起时释放并在恢复时重建、`prefers-reduced-motion` 与动效总开关生效；TUI 侧需在窗口最小化时跳过绘制但继续记账关键事件（P1；交付归属 M5/M6；设计见 `docs/guides/gui-suspend.md`）
- **FR-618**: Web 前端必须为**无框架、无打包器**的极简实现（ADR-014）：服务端直出 HTML + 原生 ES modules，文本优先、无自动播放与装饰性媒体、无 WebGL/Canvas 动画；主题仅经 CSS 变量切换（纯黑/纯白）；硬性预算：首屏 JS ≤ 50 KB（gzip）、CSS ≤ 20 KB（gzip）、单页 DOM 目标 ≤ 2 000 节点、无第三方字体；无 JavaScript 时只读视图必须可用；预算与依赖审计进 CI，超预算即失败（P1；交付归属 M6，设计见 `docs/adr/ADR-014-minimal-frontend.md`）

**前端四端对等与差异登记（2026-10-24 新增需求，交付归属 M6/M10）**

> 编号与追溯（2026-10-24 收口）：本节七条为**正式 FR 编号 619—625**，已计入 FR 计数，
> 并在 `tasks.md`（T168—T181）与 `checklist.md`（Check 263—270）挂钩；此前以“预留编号”
> 承载、不计入计数的历史见 `CHANGELOG.md` 与 ADR-032（任务 168 的 G2 决策记录）。

- **FR-619**: 四端能力登记表（单一事实源）（P1；[架构]；交付归属 M6，GUI 侧映射登记随 M10）: 系统必须提供机器可读的能力登记表，覆盖应用服务命令面与六视图：每条登记包含稳定 `SurfaceId`、类别（命令／视图）、所需 `Capability`、效果类别（读／写／破坏性）、确认要求、审计要求，以及 CUI／TUI／GUI／Web 四端状态——已实现、已排除（带理由码与锚点）、预留（带里程碑）、不适用；任何前端不得自行定义“支持什么”；`docs/matrices/feature-parity.md` 必须与登记表一致
  - 判据：Given 新增一个应用服务命令，When 未在登记表登记，Then 对等门禁失败并指出缺失的 `SurfaceId` 与所属前端；Given 登记表任一条目，When 生成矩阵，Then 每端状态与理由码／里程碑可逐行核对（前端锚点以登记表为准）
  - 证据：`crates/whcode-app/src/surface.rs`；`tests/contract/test_frontend_parity.rs`；`docs/matrices/feature-parity.md`
  - 依据：FR-610、ADR-009、ADR-032；ensure-frontend-parity 变更 spec（`.trae/specs/ensure-frontend-parity/spec.md`）；单一事实源与接口隔离原则
- **FR-620**: 差异登记与统一不可用语义（P1；[架构]；交付归属 M6）: 每一处前端排除必须使用登记表中的稳定理由码，并附 FR／ADR 锚点、范围、承担者与复审触发，禁止“说不清”的第五种状态；登记为预留或排除的能力在该端被调用时必须返回结构化 `not_supported`（`retryable = false`，`details` 含 `surface_id`、`state` 与 `milestone` 或 `reason_code`），未知路由仍为 404；不得以 404、空列表或静默成功掩盖已登记能力的不可用
  - 判据：Given CUI 预留命令，When 执行，Then 输出 `not_supported` 信封且退出码为 **55**（稳定码，介于 50 invalid_state 与 60 not_found 之间——“已登记但该端不提供”在语义上介于状态异常与不存在之间；码表同步 `contracts/cui-cli.md` §2 与 `docs/guides/cui-manual.md`）；Given Web 请求登记为预留的路径，When 处理，Then HTTP 501 且 JSON 同码；Given 未登记路径，Then 仍为 404
  - 证据：`whcode-domain` 错误码测试；CUI／Web 路由测试；ADR-032 差异表
  - 依据：FR-604、`contracts/app-service.md` §4、ADR-032
  - 兼容性（复核增补 2026-10-24）：CUI 保留命令退出码由 50（invalid_state）改为 55 属**行为变更**——CHANGELOG 必须标注 BREAKING 并给出脚本迁移说明（依赖退出码的脚本按 55 判“端未提供”，按 404 判“路由不存在”）；过渡期不提供兼容别名（退出权原则：变更显式可见，不静默兼容旧歧义语义）
- **FR-621**: 对等契约门禁与行为等价（P1；[架构]；交付归属 M6，GUI 契约测试随 M10）: 对登记表每个条目与每个适用前端，自动化测试必须证明该前端存在到同一应用服务功能的映射，或存在已登记排除／预留；同时反向检查前端清单不存在未登记的孤儿路由或动作；共享夹具必须验证同一写命令经 CUI、Web、TUI 执行后的最终状态、审计记录、权限拒绝码与错误语义一致；门禁必须包含可失败的负向用例（缺映射、矩阵篡改、过期排除）
  - 判据：Given 删除任一前端映射，When 运行门禁，Then 测试失败并指出条目；Given 篡改矩阵一行，Then 矩阵校验失败；Given 同一 purge 命令经三端执行，Then 数据库计数、审计字段与错误码一致
  - 证据：`tests/contract/test_frontend_parity.rs` 的正向与负向用例；共享夹具
  - 依据：FR-604、FR-610、V-109；SWEBOK 契约测试与证伪原则
- **FR-622**: 读取面一致（六视图与命令读取）（P1；[架构]；交付归属 M6）: TUI、GUI、Web 必须从同一应用服务数据提供六视图（会话、任务、上下文、事件、Spec 状态、diff 预览）；Web 必须新增上下文与 diff 端点及界面标签；所有视图必须有界（沿用既有上限），并区分“正确的空”（有会话但无数据）与“不可用”（数据源失败或未选择会话），不得以空列表掩盖失败；CUI 必须具备 `context budget` 读取命令；CUI 的六视图不适用性按 `CUI_COMMAND_SURFACE` 登记
  - 判据：Given 同一夹具库，When 分别读取 TUI／GUI／Web 上下文与 diff，Then 内容与顺序一致；Given 数据源失败，Then 快照摘要显式标注错误而非伪造空；Given CUI `context budget`，Then JSON 含 `schema_version`、预算、来源与截断原因
  - 证据：视图快照测试；Web API 测试；CUI 信封测试
  - 依据：FR-601、FR-603、FR-609、FR-711；`contracts/app-service.md` §2
- **FR-623**: 写入面一致（业务写命令）（P1；[架构]；交付归属 M6）: 会话 new／rename／archive／delete、任务 retry／abort、清理 purge 必须在 CUI、TUI、Web 共用同一 `whcode-app::commands` 门面：相同前置校验、相同 `Capability` 判定、相同 dry-run／确认语义、相同审计字段与错误码；TUI 必须提供对应键盘动作与确认界面；GUI 按 ADR-056 交互对等（原 `GUI_READ_ONLY_V1`，2026-11-03 翻转）；破坏性命令在任何交互端都不得无预览、无确认直接执行
  - 判据：Given 无删除能力调用者，When 任一端执行 delete，Then 均为 `permission_denied`、`retryable = false`；Given 任一端 purge 预览，Then 不产生删除与审计执行记录；Given 确认执行，Then 三端最终计数与审计一致
  - 证据：`whcode-app::commands` 测试；TUI 确认流程测试；CUI／Web 行为等价测试
  - 依据：FR-101、FR-401／408、FR-509、FR-604；ADR-009
- **FR-624**: 在线可见与游标一致（P1；[架构]；交付归属 M6）: TUI 与 Web 必须能感知其他在线端产生的更改并按持久化游标补齐；TUI 仅在游标推进时置脏并重绘一次，不得引入周期性全量重绘或新增常驻线程；Web 保持 WebSocket 广播与断线补拉；GUI 按 FR-711 使用显式刷新（登记 `GUI_MANUAL_REFRESH`）；CUI 为一次性请求响应（登记 `CUI_REQUEST_ONLY`）；每个前端必须显示游标或连接状态，不得让过期画面伪装成最新状态
  - 判据：Given 另一端写入新事件，When TUI 空闲，Then 游标推进触发一次重绘且内容更新；Given 游标未变，Then 空闲期零重绘；Given 断线重连，Then Web 从持久化游标补拉无缺口。“低频”量化（复核增补 2026-10-24）：TUI 游标检查间隔 ≥ 1000 ms（常量命名并测试断言），查询为 O(1)（`SELECT max(seq)` 类单值查询，无表扫描）；空闲 CPU 不得回归 NFR-205 实测基线（0.0% 量级，`whcode-xtask measure-resources` 复测）
  - 证据：TUI 循环测试；Web 广播／补拉测试；游标一致性测试
  - 依据：FR-605、FR-613、FR-617、FR-714；ADR-009
- **FR-625**: 显示配置一致（主题与语言）（P1；[架构]；交付归属 M6，GUI 主题已随 M10 交付，本条补 TUI／Web 一致性）: TUI、GUI、Web 必须提供四套主题（`eink-day`、`eink-night`、`amoled-night`、`terminal-green`），精确色值遵循 FR-612／FR-713，运行时切换不得要求重启；默认主题取 `ui.theme`，可被 `WHCODE_UI_THEME` 覆盖；CUI 按 `CUI_NO_THEME` 登记为终端控制；四个前端必须共用语言解析链：`ui.locale` → `WHCODE_UI_LOCALE` → `LANG`／`LC_ALL` → `zh-CN`；Web 另允许 `?locale=` 与 `Accept-Language` 作为显式覆盖；简体中文与英语必须同时可用
  - 判据：Given 任一图形前端切换四套主题，Then 色值与 FR-612／FR-713 精确一致且不重启；Given `ui.locale = en`，Then 四端界面文本均为英语；Given Web `?locale=zh-CN`，Then 覆盖配置并返回中文词条与 `lang` 属性
  - 证据：主题色值测试；Web CSS 审计与预算；i18n 解析测试；四端文本抽样
  - 依据：FR-612、FR-615、FR-618、FR-713、ADR-014、ADR-027

**内置 TLS 证书库与 Web 证书设置（2026-10-25 新增需求，交付归属 M3/M6 与装配根 M10）**

- **FR-626**: 内置 TLS 证书库与出站、入站信任装配（P0；[安全]；交付归属 M3 出站信任、M6 入站与装配根）: 系统必须提供工作区级证书库 `<workspace>/.whcode/certs/`（`settings.json`、`ca-builtin.pem`、`ca-extra.pem`、`ca-builtin.json` 种子清单、`server-cert.pem`、`server-key.pem`），全部为公开格式的明文 PEM／JSON，同目录临时文件加原子替换写入，份数与字节有上限。出站信任档位为 `builtin`（默认，可编辑的内置 Mozilla 根证书副本；首次使用由 `assets/certs/ca-bundle.pem` 种入；未修改时随程序版本保真刷新并记录新旧 SHA-256，被修改时保留并标记“已修改、内置版本较新”）或 `system`（操作系统证书库）；`ca-extra.pem` 在两种档位下都追加生效；系统库读取成功但证书数为 0 时必须返回可操作错误，不得静默回落内置库；任何档位都不得关闭证书链与主机名校验，不存在 `disable_verification` 或等价“跳过校验”开关，Dangerous 配置无法经设置页写入。入站 `serve --web` 档位为 `builtin`（默认，首次运行按工作区生成 ECDSA P-256 自签证书，SAN 含 `localhost`、`127.0.0.1`、`::1`、本机名与绑定 IP 字面量，有效期 397 天）／`external`（用户提供的 PEM 证书链与未加密私钥）／`off`（明文 HTTP，ADR-023 现状）；优先级为命令行 `--tls` > 工作区设置 > 默认 `builtin`；默认档位证书无法生成或加载时必须拒绝启动并给出可操作错误（列出 `--tls off` 与文件路径），不得静默降级明文；入站变更在重启 `serve --web` 后生效。TLS 不得放宽 ADR-023 的地址边界、token 认证与 Origin 检查；启用 TLS 时 Origin 允许集使用 `https` scheme
  - 判据：Given 新建工作区首次构造出站信任，Then 自动创建 `settings.json` 与 `ca-builtin.pem`，档位为 `builtin`，状态报告给出内置证书份数、SHA-256 与来源版本；Given 向 `ca-extra.pem` 写入企业代理 CA 并分别以 `builtin`、`system` 档位连接本地 TLS 测试服务，Then 两次握手均成功且生效根证书总数为对应基线与追加份数之和；Given 系统库可读但证书数为 0，Then 出站信任构造返回可操作错误且不使用内置库；Given 提交超限、含私钥块、空内容或不可解析的 PEM，Then 返回具体原因且原文件字节不变；Given 修改 `ca-builtin.pem` 后执行重置，Then 恢复为内置资产内容、SHA-256 与种子清单一致并清除“已修改”标记；Given 空工作区执行 `serve --web`，Then 首次生成自签证书并输出 `https://` 地址与证书 SHA-256；Given 两个独立工作区各自首次启动，Then 证书与私钥不同且不存在随包分发的固定私钥；Given 传入 `--tls off` 或把入站档位设为 `off`，Then 以明文 HTTP 启动、输出 `http://` 且该选择不被静默改回；Given 上传证书与私钥不匹配、私钥带口令、证书链不可解析或超限，Then 保存被拒绝且原配置与运行中的 TLS 状态不变；Given 绑定 RFC1918 地址且未提供 `--token-file`，Then 与引入 TLS 前一样拒绝启动；Given 内置证书距到期不足 30 天或已过期，Then 状态与启动输出给出警告，已过期时自动重新生成并记录新旧指纹，外部证书不自动替换；Given 客户端分片发送 ClientHello 或长时间不完成握手，Then 握手在既有 5 秒空闲上限内被终止，每连接缓冲有上限且不新增常驻线程
  - 证据：`crates/whcode-domain/src/tls.rs`；`crates/whcode-app/src/cert.rs`；`crates/whcode-llm/src/http/tls.rs`（`http` feature）；`crates/whcode-bin/src/tls.rs`（装配根握手层，ADR-040 代码归属：握手不迁入 `whcode-web`）；`crates/whcode-bin/src/serve.rs`；`assets/certs/ca-bundle.pem` 与 `assets/certs/SOURCES.md`
  - 依据：ADR-040（新增）、ADR-023 修订记录、ADR-031 修订记录、ADR-022（Origin scheme）、FR-606 修订；NFR-218／NFR-219（安全措施须有威胁模型、证据、代价与失效条件）
- **FR-627**: Web 证书设置页与受控证书 API（P1；[架构]／[安全]；交付归属 M6）: Web 端必须提供 `/settings/certs` 设置页（服务端直出 + 原生 ESM，纳入 FR-618 预算与简体中文／英语词条）与 `/api/certs/*` JSON API（状态、档位、CA 读取／写入／重置、服务端证书上传／重新生成／下载、连通性校验）。所有读写经既有认证、Origin 与能力判定（能力为 `settings.cert.read`／`settings.cert.write`）；成功变更写一条 `tls_config_change` 审计（含目标、动作、档位、证书份数与 SHA-256，不含 PEM 正文与私钥），审计写入失败时文件回滚并返回错误；降档操作（入站档位设为 `off`、写入空的 `ca-builtin.pem`、上传外部服务端私钥）必须显式确认；私钥只进不出——任何响应、日志、事件与审计正文都不得包含私钥，下载接口只返回公开证书 PEM 与元数据；请求体在解析前按上限拒绝（CA 512 KiB、证书链 64 KiB、私钥 16 KiB、JSON 总长 640 KiB），连接不被无界占用；入站变更返回 `restart_required = true`；两项能力在四端登记表各有状态：Web 为实现，CUI／TUI 按理由码 `web_settings_only` 排除，GUI 按 `gui_read_only_v1`／`six_view_scope` 排除，被排除端调用返回 `not_supported`；连通性校验以当前出站信任在 2 秒上限内完成握手，不发送任何凭据
  - 判据：Given 已授权调用 `GET /api/certs`，Then 返回出站档位与证书份数、内置副本是否被修改、入站档位与服务端证书主题／SAN／有效期／指纹、`restart_required`，任何字段都不含私钥；Given 局域网模式缺少或错误 token、或浏览器从非允许 Origin 发起写请求，Then 分别返回 401 与 403 信封且文件不发生变化；Given 调用者未被授予 `settings.cert.write`，Then 返回 `permission_denied`（`retryable = false`）且不写文件、不写成功审计；Given 降档请求未带 `confirm = true`，Then 拒绝并说明确认语义，带确认后执行；Given 提交超限请求，Then 在解析前拒绝且连接不被无界占用；Given 运行前端预算审计与关闭 JavaScript 的浏览器，Then 新增 JS／CSS 仍满足 FR-618 预算且无 JS 时可见只读状态与文件路径提示；Given 运行对等门禁，Then `settings.cert.read`／`settings.cert.write` 的 Web／CUI／TUI／GUI 四端状态与 `docs/matrices/feature-parity.md` 逐行一致；Given 调用 `POST /api/certs/verify` 指向合法主机与端口，Then 返回叶子证书主题、有效期与指纹或结构化错误，单线程服务循环被阻塞时长不超过 2 秒
  - 证据：`crates/whcode-web/src/api.rs`；`crates/whcode-web/frontend/settings.html` 与 `settings.js`；`crates/whcode-app/src/authz.rs` 与 `surface.rs`；`whcode-xtask frontend-budget`；`tests/contract/test_frontend_parity.rs`
  - 依据：FR-603、FR-618、FR-619—621、FR-626；ADR-040、ADR-032（理由码 `web_settings_only`）、ADR-014（前端极简实现）

**可选执行运行时（§4.7）**

- **FR-701**: 统一 Runtime Provider 接口：探测、能力声明、版本指纹、执行、取消与结果归一化（P1）
- **FR-702**: 运行时能力等级 Full/Restricted/ShellOnly；界面和门禁展示具体限制（P1）
- **FR-703**: 运行时 payload 独立分发，校验来源、版本、哈希和平台兼容性（P1）
- **FR-704**: 未启用运行时不加载其动态库、不占端口、不注册可执行工具（P0）
- **FR-705**: 脚本执行在受控子进程中进行，具有超时、输出上限、取消和可用的资源限制（P1）
- **FR-706**: 每次外部脚本执行前写入检查点；结果按脚本哈希、输入哈希、运行时指纹和工作目录策略记录（P1）
- **FR-707**: 重复执行缓存仅用于明确判定的纯函数或显式启用缓存的任务（P1）
- **FR-708**: 运行时能力不足、缺失或不兼容时返回结构化错误，不得静默跳过任务（P1）
- **FR-709**: Converge 可绑定运行时测试，保存命令、环境指纹、退出状态和结果引用（P1）
- **FR-710**: SDD Analyze 检查任务所需运行时是否可用；不可用则阻止执行并说明原因（P1）

**原生桌面 GUI（2026-10-23 新增需求，交付归属 M10）**

- **FR-711**: 系统必须提供**原生桌面 GUI** 前端，与 TUI／CUI／Web／SSH 共享同一应用服务与权限检查：v1 为**只读**六视图浏览（会话、任务、上下文、事件、Spec 状态、diff 预览）＋会话选择＋刷新，破坏性命令不经 GUI；不得直接访问数据库、不得内嵌任何浏览器引擎（ADR-026）；验收平台限定 Windows 11 amd64（ADR-013）（P1）**修订（2026-11-03，ADR-056：四端功能对等，用户指令）**：v1.0 只读口径升级为 v1.1 交互对等——新增对话视图（第 7 视图，`run_turn` 同步语义与 TUI 一致）与会话 new／rename／archive／delete、任务 retry／abort、清理 purge 的写面（破坏性命令仍预览→确认两段式）；写命令经装配根注入的执行器走 `whcode-app::commands` 唯一门面，GUI 不直连库；执行器未接入时显式 `not_supported`。资源预算（FR-712）不变并在 CI 探针复核。
  - 依据：ADR-026 铁律与 ADR-027 选型实测（`artifacts/gui-spike-2026-10-23.md`）；只读优先是为了先固定资源与可验证性，再谈写入；交互化依据＝用户对等指令 + TUI 执行器已在装配根就绪（ADR-056 侦察）
- **FR-712**: GUI 必须满足资源预算：1200×800、六视图、无动画的空闲态 **RSS ≤ 96 MB、私有内存 ≤ 80 MB、线程 ≤ 24、句柄 ≤ 256、CPU ≤ 0.2% 单核**；**默认不创建 GPU 上下文**（采用软件光栅，或在探测失败时降级而非崩溃）；CJK 字体必须按需或子集加载，不得整份常驻（P1）
  - 依据：TUI 基线 27.4 MB／4 线程、Win32 53.6 MB／8 线程、iced+软件光栅 80.9 MB／22 线程；取 iced 实测值上浮 20% 作为一版可判定预算，超出即触发复审
- **FR-713**: GUI 必须实现主题精确色值：与 FR-612 相同的三套（`#000000`／`#E6E6E6`／`#FFFFFF`）外加 `terminal-green`（纯黑 `#000000` 底 + 荧光绿 `#00FF00` 字，2026-10-24 用户新增；黑色为 OLED 兼容纯黑，可完全关断像素），共四套，不得依赖系统深色模式；文字抗锯齿允许存在，但**无彩色中间灰**（R=G=B 且亮度 32—223）像素占比必须可量化并记录，目标 ≤ 5%（单色前景三套按亮度口径的历史记录与真灰口径数值一致；`terminal-green` 为彩色前景，以截图只出现精确两色与抗锯齿过渡为主判据，亮度口径仅记录不设达标线）；主题切换不得要求重启（P1）
- **FR-714**: GUI 在窗口最小化或不可见时必须停止绘制、动画与定时轮询；恢复时先取状态快照再**单次全量重绘**（禁止逐帧追赶），恢复去抖 ≥250 ms；不得使用周期定时器驱动重绘（P1）
  - 与 FR-617 同口径；本条是 FR-617 在原生 GUI 上的可判定化
- **FR-715**: GUI 必须提供**可复现的自动化证据入口**：窗口截图、按键注入、空闲/交互资源采样（RSS／CPU／线程／句柄）三件套，结果按 `artifacts/gui-*/` 落盘并可被门禁脚本重跑；不得以人工目视作为唯一证据（P1）
- **FR-716**: 界面字体必须**完全本地化**并可区分四类文本：英语比例、简体中文比例、英语等宽、简体中文等宽各用一份不同的开源字体（OFL 类可再分发许可）；完整字体文件与许可原文入库，GUI 运行时只加载子集，子集外字符由系统字体栈回退并标注覆盖范围；不得依赖网络下载或目标系统是否安装该字体（P1）
  - 依据：用户新增任务（2026-10-23）与 ADR-028；与 FR-712“CJK 不得整份常驻”一致
- **FR-717**: TUI 的字体必须可声明与可撤销：提供命令把内置字体安装到用户级字体目录并检测当前终端是否声明使用；安装/卸载必须显式、可逆、不静默改写用户终端配置；不得声称程序能强制终端更换字体（P1）
  - 依据：终端字形由终端模拟器控制；ADR-028 第 5 条

**横切约束（任务书 §4.2/§4.4/§4.5/§4.6，验收时与 FR 同级对待）**

- 事件可靠性三级：关键事件不得静默丢弃（饱和时背压/失败/安全停止）；内容事件按追踪级别控制并留可查询标记；展示快照可合并丢弃。“实时广播 + 数据库写入”不得被描述为自动原子双写
- 检查点时序：外部工具执行前先提交 prepared 意图与检查点；启动后标记 running；结束后记录输出摘要、退出码与副作用凭证，再于同一事务登记结果
- 空间回收：CHECKPOINT 同步 WAL 并可能部分回收；`db compact` 采用“复制—校验—切换—备份—回滚”流程
- 三端对等：相同业务能力、权限检查、状态迁移、错误语义和可审计性一致；不要求视觉/交互一致
- 上下文加载器契约：返回 items + next_cursor + consumed_budget + truncated_reason

### ZCode 4.0 功能与 UI 1:1 对齐（任务书 v4，2026-11-30）

- **FR-809**: ZCode 4.0 对齐基线与对等矩阵：以 `local/zcode-src` 的 `v4.0.0`
  （commit `a4b4445141eb7d3b3e99eada9292775383bfc44e`）为唯一源码基线；建立覆盖 16 域与
  UI 七组表面的矩阵，每面登记 `已对齐`／`部分`／`缺`／`有意差异` 四态；`缺` 必须有目标 FR，
  `有意差异` 必须写理由、代价、承担者与复审触发；不允许未登记差距
  - 依据：ADR-105；`research/zcode4-comparison/`；`docs/guides/zcode4-alignment.md`
  - 判据：Given 矩阵行，Then 有 ZCode 证据路径、WHCode 锚点、状态与目标 FR；Given `缺` 行，
    Then 目标 FR 在档；Given `有意差异` 行，Then 理由与复审触发非空；Given 上游 commit 变化，
    Then 复审触发可执行
  - 证据：`docs/matrices/zcode4-ui-parity.md`、`research/zcode4-comparison/inventory.md`、
    `ui-parity.md`；Check 510

- **FR-810**: V4 会话投影协议适配：UI 按只读投影行渲染，不从平铺消息数组重新推导
  turn、时间线、结束状态或动作可用性；快照原子替换、增量连续、gap／epoch 变化触发重同步，
  迟到帧不得覆盖新状态；写命令带 `commandId` 幂等身份与可选 `baseRevision`；投影行覆盖
  turn 头、用户输入、assistant 正文、reasoning、工具调用、artifact、子代理、hook 与
  timeline marker；WHCode 以事件表为事实源，新增适配层而非复制 TypeScript 实现
  - 依据：ADR-105；`docs/v4-refactor/02-projection.md`、`04-sync-and-recovery.md`、
    `10-protocol-spec.md`
  - 判据：Given 快照，Then 原子替换且 UI 不自行推导状态；Given 增量 gap／epoch 变化，
    Then 触发重同步且迟到帧被拒；Given 写命令重放，Then `commandId` 幂等；Given 投影行，
    Then kind 与状态封闭
  - 证据：`crates/whcode-app` 投影适配、`crates/whcode-web/src/ws.rs`；Check 511

- **FR-811**: Web 端会话区布局对等（试点）：会话态消息区与 composer 共用同一纵向滚动
  视口；composer 在视口内 sticky 到底；底部 16px 留白在视口之外；主列宽度按 864／1280
  断点切换（`<864` 全宽；`864—1279` 为 `calc(100% - 96px)` 且最大 56rem；`≥1280` 为
  `calc(100% - 384px)` 且最大 72rem）；消息轮次水平 16px、`md` 起 24px；dock 水平 8px；
  无 JS 时历史完整可读；Web 预算不破
  - 依据：ADR-105；`docs/v4-refactor/v4-chat-layout-parity.md`；
    `research/zcode4-comparison/ui-parity.md` §2.1
  - 判据：Given 会话页 HTML，Then 消息区与 composer 位于同一滚动视口且 dock 为 sticky；
    Given CSS，Then 断点与宽度值存在；Given 无 JS，Then 历史可读；Given 预算审计，
    Then JS／CSS／DOM 不超限
  - 证据：`crates/whcode-web/frontend/chat.html`、`styles.css`、`assets.rs` 结构断言；
    Check 512

- **FR-812**: GUI／TUI 会话区布局收口：GUI 与 TUI 的 composer 与消息区关系、宽度与底部
  留白按 FR-811 的语义收口；原生 GUI 不得引入 WebView／CEF／Tauri／Electron；TUI 保持
  终端行模型与按键语义；未完成端在矩阵登记“部分”，不得写成已对齐
  - 依据：ADR-105；ADR-026；ADR-027；`crates/whcode-gui`、`whcode-tui`
  - 判据：Given GUI 会话视图，Then composer 与消息区同一可视区且滚动到底可达；Given TUI，
    Then 对话流与输入区语义一致；Given 资源探针，Then RSS／线程／句柄／CPU 达标
  - 证据：`crates/whcode-gui/src`、`crates/whcode-tui/src/render.rs`；Check 513

- **FR-813**: 会话与任务侧栏对等：会话列表支持搜索、排序、归档分组、置顶、未读与时间线
  分组；任务列表支持分组视图、任务草稿、文件变更摘要与通知路由；`sessions-index` 只提供
  列表活性与实时摘要，`tasks` 提供持久任务行与组织态，客户端按字段级 join；组织态写入
  有审计、可撤销、有上限
  - 依据：ADR-105；`docs/v4-refactor/06-ui.md`、`14-sessions-index.md`；
    `docs/ui/sidebar-task-view-switcher.md`
  - 判据：Given 任务行，Then 置顶／归档／未读状态持久且可撤销；Given 两个索引，Then
    客户端不复制事实源；Given 大量任务，Then 分页有界
  - 证据：`crates/whcode-store` 迁移、`crates/whcode-app/src/task.rs`、前端侧栏；Check 514

- **FR-814**: 工作区多会话分屏与 side pane：支持 1—4 个 pane、pane 布局持久化、焦点路由、
  draft pane、session pane、关闭／拆分；side pane 支持标签、全视图、终端标签与工作区文件树；
  同一 workspace 的连接按 topic 复用，不按 pane 新建连接；pane 关闭只释放视图，不停止会话；
  后端不新增常驻线程
  - 依据：ADR-105；`docs/v4-refactor/06-ui.md`；`docs/ui/side-pane-tabs.md`、
    `terminal-sessions.md`、`workspace-file-tree.md`
  - 判据：Given 四个 pane，Then 焦点路由唯一且快捷键作用于 focused pane；Given 布局持久化，
    Then 重启恢复；Given pane 关闭，Then 会话仍可恢复；Given 连接，Then 按 topic 复用
  - 证据：`crates/whcode-gui` 布局层、`crates/whcode-web` 前端；Check 515

- **FR-815**: 命令面板与快捷键：提供 Cmd／Ctrl+K 命令面板，按名称、别名与来源过滤可执行
  命令；快捷键可发现、可配置、冲突可检测；键盘焦点可见、无陷阱；命令执行走既有
  `FrontendCommand` 与权限检查，不绕过审计
  - 依据：ADR-105；`docs/ui/command-center-cmd-k.md`、`quickpick-command-palette.md`、
    `docs/desktop/shortcut-settings-spec.md`
  - 判据：Given Cmd／Ctrl+K，Then 面板打开且焦点在搜索框；Given 过滤词，Then 结果按名称与
    来源匹配；Given 执行命令，Then 与菜单路径同一权限与审计；Given 冲突快捷键，Then 显式提示
  - 证据：前端命令面板模块、快捷键注册表；Check 516

- **FR-816**: 设置与个性化：设置页覆盖外观、个性化、模型供应商、用量统计、快捷键、
  插件／Hook／MCP、证书与字体；设置项有默认值、可撤销、持久化位置明确；模型供应商支持
  两栏布局与能力徽标；用量面板只读、有界、不记录会话正文
  - 依据：ADR-105；`docs/ui/settings-*.md`；FR-626／717／773
  - 判据：Given 设置项，Then 默认可见、可改、可撤销；Given 重启，Then 持久化；Given 用量
    面板，Then 不含正文与凭据；Given 供应商，Then 能力徽标与目录一致
  - 证据：`crates/whcode-web` 设置页、`crates/whcode-gui` 设置视图；Check 517

- **FR-817**: 预览、文件与 diff：提供文件预览、代码查看、diff 查看、markdown 与 mermaid
  渲染、Office／PDF／PPTX 预览与图片预览；桌面端使用原生渲染或系统应用打开，**不得**嵌入
  浏览器引擎；预览内容有大小上限、类型白名单与路径边界；diff 与工具卡共享脱敏管线
  - 依据：ADR-105；ADR-026；`docs/ui/file-display.md`、`diff-viewer.md`、
    `office-file-preview.md`
  - 判据：Given 文件类型，Then 白名单内可预览、超限拒绝；Given 路径越界，Then 拒绝；
    Given diff，Then 脱敏且可折叠；Given 桌面端，Then 无 WebView 依赖
  - 证据：前端预览模块、`view.diff`；Check 518

- **FR-818**: 计划模式与 Goal：在既有计划模式上新增会话目标（Goal）的设置、替换、恢复、
  只读查询、验证分界与 todo 摘要；`/goal`、`/target`、`/goal replace`、`/goal resume`
  在发送边界分类，运行中排队而不是降级为普通提示词；目标状态由会话运行时拥有，经投影
  暴露；退出计划模式仍需人工确认
  - 依据：ADR-105；`docs/v4-refactor/v4-goal-command-parity-plan.md`；
    `docs/chat/goal-*.md`；FR-774
  - 判据：Given `/goal A`，Then 设置或替换目标而非普通消息；Given 运行中 `/goal`，
    Then 入队且保序；Given `/goal resume`，Then 恢复目标；Given 空 `/goal`，Then 提示且不
    创建普通提示；Given 计划模式退出，Then 人工确认
  - 证据：`crates/whcode-app` goal 模块、`crates/whcode-tools` 命令解析；Check 519

- **FR-819**: 动态工作流与子代理编排：子代理支持后台运行、join、看门狗超时、事件镜像与
  结果摘要；动态工作流支持声明式步骤、并发上限、取消与失败传播；子代理 UI 显示颜色、
  模型徽标与工具徽标；并发受 ADR-106 全局预算约束，不每会话新增常驻线程
  - 依据：ADR-105；ADR-106；`docs/dynamic-workflow/*`、`docs/agent-background-subagent-join.md`
  - 判据：Given 后台子代理，Then 可 join 且超时终止；Given 工作流并发，Then 不超全局上限；
    Given 子代理失败，Then 结构化传播；Given UI，Then 状态与徽标一致
  - 证据：`crates/whcode-app/src/queue.rs`、`crates/whcode-tools` 子代理工具；Check 520

- **FR-820**: 技能、插件与 Hook：技能目录支持生命周期、slash 建议、`$` mention 与外部
  只读导入；Hook 支持生命周期事件、matcher 与信任审批；插件市场与运行期加载**登记不排期**
  （与静态分层、零 unsafe 冲突），但外部 agent 配置只读导入可用；所有执行面默认拒绝、
  显式信任、可撤销
  - 依据：ADR-105；ADR-053；ADR-104；`docs/hooks-runtime-contract.md`、
    `docs/plugin-marketplace-ui-ux.md`
  - 判据：Given 技能目录，Then slash／`$` 可发现；Given 未信任 Hook，Then 不执行；
    Given 外部配置导入，Then 只读且不执行；Given 插件市场，Then 矩阵登记“登记不排期”
  - 证据：`crates/whcode-app/src/skills.rs`、Hook 信任模块；Check 521

- **FR-821**: 自动化与定时任务：支持有界定时任务、空闲时段任务、幂等键、失败重试上限与
  唤醒预算；默认关闭、可撤销；不得以周期定时器维持常驻线程；任务创建会话时必须有去重与
  速率上限
  - 依据：ADR-105；ADR-106；NFR-211；`docs/automation-*.md`、`docs/off-peak-task/*`
  - 判据：Given 定时任务，Then 幂等创建且重试有上限；Given 空闲，Then 不常驻轮询；
    Given 重复投递，Then 不重复建会话；Given 关闭，Then 撤销生效
  - 证据：`crates/whcode-app` 调度模块、store 迁移；Check 522

- **FR-822**: 远程、分享与移动：SSH 远程开发保持既有能力；会话分享扩展为本地脱敏导出包
  （默认排除凭据、追踪原文与正文之外的材料），可选落地页；手机远控与 Bot Channel
  **登记不排期**，需先有配对、最小权限与回环默认的安全 ADR
  - 依据：ADR-105；FR-752；ADR-013；`docs/conversation-share-v1.md`、
    `docs/mobile-remote-control-android.md`
  - 判据：Given 分享导出，Then 凭据与敏感材料不在包内；Given SSH，Then 既有白名单与 TOFU
    不变；Given 移动／Bot，Then 矩阵登记“登记不排期”
  - 证据：`crates/whcode-app/src/share.rs`、SSH 前端；Check 523

- **FR-823**: 模型供应商与 Coding Plan：模型目录、能力徽标与解析链对齐；发送、切换、
  恢复三条路径使用同一解析链；Coding Plan 作为可选供应商能力，默认关闭、凭据不落库、
  可撤销；不强制账户或联网
  - 依据：ADR-105；ADR-031 修订；FR-773；`docs/chat/model-resolution-chain-audit.md`
  - 判据：Given 发送／切换／恢复，Then 解析结果一致；Given 目录缺失，Then 回退自由输入；
    Given Coding Plan 未配置，Then 核心能力可用；Given 凭据，Then 不落库
  - 证据：`crates/whcode-app/src/llm.rs`、`crates/whcode-llm`；Check 524

- **FR-824**: 多模态与设备面：图片输入、浏览器操作与计算机使用能力按“权限面单独 ADR、
  默认关闭、显式授权、可撤销”推进；设备模拟器与外部应用控制不在默认安装内；所有外部
  输入有大小、类型与路径上限；失败如实上报，不伪造成功
  - 依据：ADR-105；NFR-218／219；`docs/browser-use/*`、`docs/cua/*`
  - 判据：Given 图片输入，Then 类型与大小校验；Given 浏览器／CUA 未授权，Then 不执行；
    Given 失败，Then 结构化错误；Given 默认安装，Then 不含设备控制组件
  - 证据：`crates/whcode-llm` 多模态、能力注册表；Check 525

- **FR-825**: 反馈、诊断与更新：提供反馈包导出、日志导出、崩溃捕获与发布说明；反馈包
  默认脱敏、排除凭据与会话正文，用户可预览与取消；自动更新默认关闭或显式确认，不静默
  联网；诊断信息有界、可复现
  - 依据：ADR-105；NFR-218；`docs/ui/feedback-*.md`、`docs/desktop/auto-update-*`
  - 判据：Given 反馈包，Then 凭据与正文不在包内；Given 用户取消，Then 不上传；Given 更新，
    Then 显式确认；Given 诊断，Then 有界且可复现
  - 证据：`crates/whcode-app` 诊断模块、发布脚本；Check 526

- **FR-826**: 并发优先全局要求：相互独立、无数据依赖、无顺序要求的工作默认并行；CPU
  使用固定大小工作线程池（默认 `min(可用核数, 8)`），I/O 并发上限显式；禁止无界 `spawn`、
  每会话常驻线程、无界队列；每个并行批次有父作用域、取消、超时、错误传播与顺序重排；
  首批并行面（turn 工具、MCP、LSP、索引、检索、Web 请求、门禁、GUI 后台任务）有设计档案
  与同夹具前后测量；不达标即回退
  - 依据：ADR-106；NFR-211／216／217；`docs/guides/performance-and-concurrency.md` §7
  - 判据：Given 独立工作，Then 默认并行或有书面串行理由；Given 并行批次，Then 线程与队列
    有界、输出顺序可判定；Given 测量，Then 吞吐与资源不回归；Given 未并行面，Then 登记理由
  - 证据：执行器实现、并发测试、`artifacts/` 测量；Check 527

- **FR-827**: 既有代码复核与重写：对 17 个成员 crate＋`tests` 全量复核，输出四级结论
  （保持／重构／重写／退役）；重写判据为并发模型错误、串行瓶颈无法局部修复、契约不一致、
  资源无界或无法测试；重写先写行为契约与失败路径测试，一次一个 crate／子系统，前后同夹具
  测量，可单独回退；不得引入 `unsafe` 或降低安全、资源、平台与对等约束
  - 依据：ADR-108；ADR-015；NFR-215／216
  - 判据：Given 复核表，Then 17 个 crate＋`tests` 均有结论与证据；Given 重写，Then 有契约、
    测试、测量与回退；Given 保持，Then 有回归测试；Given 退役，Then 白名单与文档更新
  - 证据：`artifacts/crate-review-<date>.md`；Check 528

- **FR-828**: 工具链 Rust-only 与 Python 禁令：构建、测试、门禁、诊断、清理、打包、发布、
  审计工具一律 Rust；仓库内不得有被执行的 Python；CI 不安装 Python；允许 Rust 工具面、
  DuckDB CLI 数据面与 Shell／PowerShell 胶水三类执行者；迁移按批次保持输出与退出码等价；
  新增 `toolchain_no_python` 契约测试（含植入样本失败路径）；删除 `requirements-dev.txt`
  与 CI 的 Python 步骤
  - 依据：ADR-107；任务书 v3.1 TB-02／TB-03；`docs/guides/rust-toolchain-policy.md`
  - 判据：Given 已跟踪文件与 workflow，Then 无 Python 执行路径；Given 迁移批次，Then 旧／新
    输出与退出码对照；Given 植入样本，Then 契约失败；Given 文档命令，Then 使用 Rust 子命令
  - 证据：`crates/whcode-xtask`（计划）、CI workflow、契约测试；Check 529

- **FR-829**: 构建体积、缓存与及时清理：`[profile.dev] debug = "line-tables-only"`、
  `[profile.release] strip = "symbols"`；release 主程序 ≤ 40 MiB（未压缩）；每个检出只用
  仓库根 `target/`；CI Cargo 缓存键含 `os`、`rustc -Vv` 哈希、目标三元组、`Cargo.lock`
  哈希与 feature 集；清理阈值沿用 `target/` > 60 GiB、TEMP `whcode-*` > 200、任务收口／
  发布前；`whcode-xtask cache report` 输出体积，`cache prune [--apply]` 默认 dry-run；
  `--apply` 在 xtask 位于 `target/` 外时执行 `cargo clean`，位于 `target/` 内时因 Windows
  不允许删除运行中的可执行文件而明确拒绝并提示直接 `cargo clean`（不复制、不启动动态路径
  进程）；清理结果落证据文件
  - 依据：ADR-109；任务书 v4 修订 TB-14；NFR-226；`docs/guides/build-cache-policy.md`
  - 判据：Given `Cargo.toml`，Then 两个 profile 设置存在；Given release 构建，Then
    `whcode.exe` ≤ 40 MiB；Given `cache report`，Then 四类体积可读；Given `cache prune`
    无 `--apply`，Then 只报告不删除；Given `--apply` 且 xtask 在 `target/` 外，Then 执行
    `cargo clean` 并报告释放量；Given xtask 在 `target/` 内，Then 返回 2 并提示直接
    `cargo clean`；Given 清理批次，Then 证据可定位
  - 证据：`Cargo.toml`、`crates/whcode-dev/src/bin/xtask/cache.rs`、
    `artifacts/build-cache-2026-12-01.txt`；Check 530

- **FR-830**: ZCode 4.2.0 对齐基线与四态重判：以 `4.2.0`（commit
  `82a618d43999f50b22115cfba5d602ec2c6b9e8b`，2026-12-07）为唯一功能与 UI 1:1 对齐基线，把
  `docs/matrices/zcode4-ui-parity.md` 的面级清单按新 commit 逐域重判四态（已实现／部分／有意差异／
  未登记差距），未登记差距不得宣称已对齐，重判结果与复审触发随矩阵受校验
  - 依据：ADR-123；任务书 v6 TB-15；`docs/guides/zcode4-alignment.md`
  - 判据：Given 基线 commit 与旧基线 `a4b44451`，Then 矩阵每行记录 4.2.0 证据路径、WHCode 锚点、
    目标 FR 与复审触发；Given 四态判定，Then 每面有 ZCode 证据路径、四态取值与差异理由；Given
    与 WHCode 铁律冲突的面，Then 登记为可选默认关闭或登记不排期并写明理由与代价
  - 证据：`docs/matrices/zcode4-ui-parity.md`、`whcode-xtask counts`／`traceability`；Check 532

- **FR-831**: V4 投影与会话摘要字段增量：投影快照与增量帧补齐 `latestFileChanges`（最近有文件
  修改的轮次引用，additive、可缺席，迟到旧轮不得抢占新轮）与 `completedActivityCount`（当前批次
  独立子代理与已完成 Workflow 的成功数），会话摘要补齐 `activeInputClientId`（取自当前执行输入
  命令信封的 `clientId`，仅执行中且输入带该字段时出现），`editUserQuery` 补齐 `replacementKind`；
  全部只读、有界，随快照原子替换与增量推送，无数据时为显式缺省值而非缺键
  - 依据：ADR-123；任务书 v6 TB-16；`docs/v4-refactor/02-projection.md`、
    `docs/v4-refactor/10-protocol-spec.md`、`docs/v4-refactor/14-sessions-index.md`、
    `docs/v4-refactor/16-timeline-authority-plan.md`
  - 判据：Given 会话投影响应，Then 四类字段存在时返回、缺席时给显式缺省与缺省原因；Given 迟到旧轮
    文件变更，Then 不覆盖当前轮选择；Given `completedActivityCount`，Then 只计当前批次成功、
    排除历史与 Workflow 内部重复计数；Given `replacementKind` 未知值，Then 回 `unknown` 并保留
    原因码、不透传原文
  - 证据：`crates/whcode-app/src/projection.rs`（计划）、`crates/whcode-web/src/ws.rs`（计划）、
    `docs/v4-refactor/02-projection.md`；Check 533

- **FR-832**: 会话摘要四类胶囊：输入框上方摘要固定顺序为 Goal、Todo、Changes、后台活动，各类
  有内容才显示、无内容不占位；收起态给短目标与计数，展开态给完整清单；Changes 只展示当前会话
  最近一个有文件修改的轮次（读取 Agent 写入记录与保存的 Diff，不读 Git 暂存区、不扫描工作区、
  不解析模型正文推测归属），Git 分支与提交入口位于浮层下方独立区域且不混合计数；后台活动胶囊
  合并终端、子代理与 Workflow，按当前批次成功与失败计为“已结束 N”，停止只在详情展示
  - 依据：任务书 v6 TB-16；`docs/ui/chat-summary-panel.md`；NFR-218
  - 判据：Given 四类同时出现或任意子集，Then 顺序固定、无空占位、无重复旧入口；Given 会话无文件
    修改轮次，Then Changes 缺省而 Git 区域仍可用；Given 上一批次已收起，Then 新的真实输入接纳后
    旧结束明细不复活、数字保留至首次新活动；Given 桌面与手机，Then 消费同一 snapshot／delta、
    不新增轮询或第二份状态源
  - 证据：`docs/ui/chat-summary-panel.md`、`crates/whcode-app/src/summary.rs`（计划）；Check 534

- **FR-833**: Composer 附件与编辑态：附件上限 10 个并逐类校验类型与字节上限；PDF 以页区间与文本
  锚点引用，不内嵌渲染引擎；附件预览统一走既有原生预览面或系统默认应用（无内嵌浏览器壳，
  ADR-026）；编辑态可回滚（rewind）到编辑前快照，回滚事件与原因可查询
  - 依据：任务书 v6 TB-17；`docs/ui/chat-file-attachments.md`、`docs/ui/composer-edit-mode.md`；
    ADR-026；NFR-215
  - 判据：Given 添加第 11 个附件，Then 结构化拒绝并提示上限 10；Given PDF 页数超过 10 且模型可按页
    读取，Then 不发送 PDF 数据、PDF 块位置换成引用文字并提示用 Read 的 pages 参数分页（路径须以
    `.pdf` 结尾，页数未知则照常整份发送）；Given 附件点击，Then 图片走图片预览，文本／PDF／视频／
    Office 走右侧面板附件预览 tab（无右侧面板的移动壳走弹窗），其它类型不可点；Given 编辑态勾选
    “同时重置文件”，Then 发送时才提交 `workspaceMode=rewind`，文件冲突时文件与对话均不变
  - 证据：`docs/ui/chat-file-attachments.md`、`docs/ui/composer-edit-mode.md`、
    `crates/whcode-app/src/composer.rs`（计划）；Check 535

- **FR-834**: 轮次导航 rail 与用户消息纯文本：左侧 rail 仅在存在两个及以上可导航 query 且会话容器
  宽度达到 800px 时显示，低于阈值隐藏且不预留占位，高峰与圆点位置与该 turn 对齐，支持
  `prefers-reduced-motion`；V4 user row 以纯文本与附件呈现并提供复制与编辑入口，`actions.canEdit`
  由 CLI 投影裁决，编辑在底部 composer 完成、原消息保留占位，发送时才提交 `editUserQuery`
  - 依据：任务书 v6 TB-17；`docs/ui/conversation-turn-navigator.md`、
    `docs/ui/user-message-plain-text.md`
  - 判据：Given 多轮会话且宽度达到 800px，Then rail 条目与 turn 头一一对应且跳转定位正确；Given
    宽度低于 800px，Then rail 隐藏且不触发高成本历史补拉；Given 不可编辑行，Then 不显示编辑入口；
    Given 编辑提交，Then 原消息与编辑后文本并存、游标不漂移、事件表无改写
  - 证据：`docs/ui/conversation-turn-navigator.md`、`docs/ui/user-message-plain-text.md`、
    `crates/whcode-tui`／`crates/whcode-gui`（计划）；Check 536

- **FR-835**: 工作区顶栏、Changes 浮层与 Git 区域：顶栏显示工作区路径、分支与变更计数；Changes
  浮层列出变更文件并支持打开与复制引用；Git 区域提供状态、暂存与提交入口，全部经应用服务命令
  完成（SQL 只在 store，ADR-018），前端不直连数据库
  - 依据：任务书 v6 TB-17；`docs/ui/workspace-header-structure.md`、
    `docs/ui/task-file-change-summary.md`
  - 判据：Given 工作区有未提交变更，Then 顶栏计数与浮层条目一致且刷新有界；Given 打开文件请求，
    Then 走既有工作区命令并返回可显示路径；Given 非 Git 目录，Then Git 区域显式空态而非报错
  - 证据：`docs/ui/workspace-header-structure.md`、`docs/ui/task-file-change-summary.md`、
    `crates/whcode-app/src/workspace.rs`；Check 537

- **FR-836**: worktree 任务与设置页按设备管理：worktree 只作为会话 cwd（旧“每个 worktree 一个
  工作区”模型已推翻），任务行的 workspace key 仍取项目；设置在设置页按设备统一管理 ZCode 创建的
  worktree（查看、打开、逐个异步删除，删除不阻塞其他操作），不提供自动清理、批量删除与自定义根
  目录；手机与 Web 远控隐藏创建入口与设置页分区，已有 worktree 任务照常使用；远程项目
  （SSH／WSL／Docker）与本地行为相同，操作由所在设备的 Host 执行
  - 依据：任务书 v6 TB-17；`docs/git/worktree.md`
  - 判据：Given 多设备 worktree，Then 按设备分组且创建记录归属于执行设备的 Host；Given 删除请求，
    Then 异步执行、失败可重试、中断后残留状态可判定（无任务或删除未完成）；Given 远端设备不支持
    `managedWorktrees` 能力，Then 入口按“当前 Agent 版本不支持”禁用而非报错
  - 证据：`docs/git/worktree.md`、`crates/whcode-app/src/worktree.rs`（计划）；Check 538

- **FR-837**: 远程项目导航五态与自动恢复：导航状态机为已连接、已断开、重连中、失败、未知五态，
  断连后按事件游标自动恢复并保留最后可见位置；状态可查询，恢复失败给结构化原因码，未知态显式
  标注而非推测
  - 依据：任务书 v6 TB-17；`docs/remote/project-first-remote-navigation-spec.md`、`docs/remote/data-sync.md`；
    ADR-013
  - 判据：Given 连接中断，Then 进入重连中并记录原因；Given 恢复成功，Then 事件按游标补齐、无重复
    无遗漏且可见位置保持；Given 恢复失败，Then 停在失败态、可重试且不静默丢帧
  - 证据：`docs/remote/project-first-remote-navigation-spec.md`、`docs/remote/data-sync.md`、
    `crates/whcode-app/src/remote.rs`（计划）；Check 539

- **FR-838**: 供应商扩展目录：内置目录补齐 Gemini 4、GLM-5.4、MiniMax M4 与 TokenHub 聚合入口，
  均按既有能力徽标与解析链呈现；TokenHub 与海外加油包为可选能力，默认关闭，凭据不落库与日志、
  可撤销，不强制账户或联网；目录缺失时回退自由输入
  - 依据：任务书 v6 TB-18；`docs/builtin-provider-maintenance/gemini-4.md`、`glm-5-4.md`、
    `minimax-m4.md`、`tokenhub-aggregator.md`、
    `docs/coding-plan/overseas-credits-pack-prototype.md`；NFR-218
  - 判据：Given 目录条目，Then 能力徽标与实测能力一致、发送／切换／恢复解析一致；Given TokenHub
    未配置，Then 核心能力可用且不发起外部请求；Given 凭据输入，Then 不入库、不进日志与事件
  - 证据：`docs/builtin-provider-maintenance/*.md`、`crates/whcode-llm`（计划）；Check 540

- **FR-839**: API Key 输入与思考档位 UI：API Key 输入默认遮蔽，点眼睛图标显式查看明文，全部字符（含
  下划线）在任何界面缩放与系统显示缩放下不被裁剪，输入框用最小高度而非固定高度（默认 36px），
  密钥不落库、不进日志与事件；思考档位为按模型声明档位的离散滑杆，档位为空时显示占位提示而非
  伪选中，新建任务且无文字草稿时按 Recent 校验补同模型最高档，已有会话的失效档位留空不补
  - 依据：任务书 v6 TB-18；`docs/settings-model-provider-api-key-input.md`、
    `docs/composer-model-thinking.md`
  - 判据：Given 打开明文查看，Then 任意缩放档位下所有字符可见、框高不低于 36px；Given 密钥输入与
    错误提示，Then 错误文案不含密钥片段、密钥不入库与日志；Given 档位选择，Then 按模型声明的
    `reasoningLevel.values` 顺序逐格选择、非法值拒绝；Given 已有会话档位失效，Then 留空并提示、
    不静默改成第一档
  - 证据：`docs/settings-model-provider-api-key-input.md`、`docs/composer-model-thinking.md`、
    `crates/whcode-app/src/llm.rs`；Check 541

- **FR-840**: 子代理内置模型覆盖与运行态：内置 general-purpose 与 Explore 支持三态（默认、跟随
  主模型、指定模型），默认规则在 Coding Plan 下父模型为 GLM-5.4／GLM-5.3 时改用同 Provider 的
  GLM-5.3-Flash 并按最高档补档位，Flash 不可用时退回继承主模型且不报错，显式覆盖缺档位则报错；
  运行态中 parked 复用 running 加可选字段 `parked: true`，lost 按父会话当前 runtime 登记表判定，
  不新增轮询、计时器或第二份状态源
  - 依据：任务书 v6 TB-18；`docs/subagents-built-in-model-overrides.md`、
    `docs/subagent-session-directory.md`
  - 判据：Given 三态切换，Then 生效范围与恢复默认路径一致、覆盖与跟随主模型互斥；Given Coding Plan
    下 GLM-5.4／5.3 父模型，Then 子任务用 GLM-5.3-Flash 且补最高档，Flash 不在目录时回退继承；
    Given 上一代 runtime 遗留子代理，Then 判为 ended 并按终态显示 success／failed／cancelled／
    lost，不静默丢弃
  - 证据：`docs/subagents-built-in-model-overrides.md`、`docs/subagent-session-directory.md`、
    `crates/whcode-app/src/subagents.rs`（计划）；Check 542

- **FR-841**: 技能实时目录扫描失败分级与 node-repl 裸引用提醒：技能根目录自身不可读时记一条根级
  `skill_scan_failed` 且该根结果为空；单个直接子条目不可读时跳过该条目并记条目级警告，同根其他
  技能照常加载；ENOENT 与 ENOTDIR 属常态缺失不报诊断，插件来源的根保持整根失败；监听关闭后迟到的
  报错不再抛出（chokidar 补丁）；node-repl 每次调用都是新 kernel，仅当结果为 ReferenceError 且
  消息匹配 `agent`／`tab`／`browser`／`app` 的 `is not defined` 时在结果尾部追加常量提醒，不认
  TypeError、不按 turn 计数
  - 依据：任务书 v6 TB-19；`docs/skills-live-catalog.md`、`docs/mcp-stateless-node-repl.md`
  - 判据：Given 根目录 stat 失败，Then 根级诊断一条且结果为空；Given 单个条目权限错误，Then 跳过
    该条目、同根其余可用并记条目级警告；Given 上次采纳已有同一诊断且内容未变，Then 不重复记 warn；
    Given 裸引用错误，Then 追加一次常量提醒且成功路径不变；Given TypeError 或其它错误，Then 不追加
  - 证据：`docs/skills-live-catalog.md`、`docs/mcp-stateless-node-repl.md`、`crates/whcode-tools`
    ／`crates/whcode-speckit`（计划）；Check 543

- **FR-842**: Hook 未绑定入口脚本提示：没有可识别 scriptEntry 的项目 Hook，在 Hook 来源面板命令
  下方显示一行说明——只信任这条命令本身、不检查它调用的脚本，脚本被修改不会要求重新信任，建议
  改成按相对路径直接调用工作区脚本（Windows 上用 process 写法）；提示由配置快照的
  `scriptUnbound` 派生，不新增按钮、审核状态或 Trust 字段，也不改变 Admission；有 scriptEntry
  （含入口不可用）的条目不显示该提示
  - 依据：任务书 v6 TB-19；`docs/specs/workspace-hook-trust.md`、
    `docs/workspace-hook-trust-user-guide.md`；ADR-114
  - 判据：Given 无 scriptEntry 的命令式 Hook，Then 显示未绑定说明且信任前后都显示；Given 已绑定
    入口脚本的 Hook，Then 不显示该说明；Given 提示渲染，Then 行内按钮数量不变、不新增 Trust 字段、
    信任状态与执行路径不变
  - 证据：`docs/specs/workspace-hook-trust.md`、`crates/whcode-app/src/hooks.rs`（计划）；Check 544

- **FR-843**: 浏览器扩展后端与本机 HTML 预览边界：Chrome 扩展运行期加载为可选能力，默认关闭，
  需显式授权与组件签名校验；本机 HTML 预览只经回环服务与白名单目录、有大小上限，不内嵌浏览器
  引擎作为桌面壳（ADR-026），不执行未沙箱化的第三方脚本
  - 依据：任务书 v6 TB-19；`docs/browser-use/2026-11-18-chrome-extension-backend-spec.md`、
    `docs/browser-use/local-html-preview.md`；ADR-026；NFR-218／219
  - 判据：Given 扩展未授权，Then 不加载运行期组件；Given HTML 预览请求，Then 仅回环与白名单目录、
    超限拒绝；Given 预览渲染实现，Then 不新增内嵌浏览器壳依赖、进程与句柄不越预算
  - 证据：`docs/browser-use/2026-11-18-chrome-extension-backend-spec.md`、
    `docs/browser-use/local-html-preview.md`、`crates/whcode-platform`（计划）；Check 545

- **FR-844**: 会话分享降级分组与二次确认：分享导出按材料分组并显式提示降级范围（追踪级别决定
  正文与工具输出是否入包），导出前二次确认；默认排除凭据、会话标识与证书材料派生值；取消则不
  生成包、无残留
  - 依据：任务书 v6 TB-19；`docs/conversation-share-v1.md`；NFR-218
  - 判据：Given 追踪为 redacted，Then 包内不含凭据与正文敏感段；Given 导出请求，Then 分组清单
    与二次确认前置；Given 取消，Then 不生成文件、无可恢复残留
  - 证据：`docs/conversation-share-v1.md`、`crates/whcode-app/src/share.rs`；Check 546

- **FR-845**: 反馈当前模型上报与日志脱敏计数白名单：反馈单携带用户提交那一刻所在会话正在用的模型
  （provider／modelId、推理档位、模型来源），来源是会话窗格而非 workspace 配置，拿不到时写“未上报”
  并给出原因（没有打开的会话／所指任务未打开／会话尚未选择模型），有模型时不出现“未上报”；日志与
  诊断导出的脱敏按 token 计数键名白名单放行计数（计数词前缀与显式 CLI 计数键，大小写与连字符不敏感），
  `refresh_tokens`／`session_tokens`／`refreshTokens` 与任意 `*_tokens` 仍脱敏，`public_key`、
  `tokenizer`、`author`、`build_snapshot` 不算计数
  - 依据：任务书 v6 TB-19；`docs/feedback-simplified-flow.md`、
    `docs/desktop/log-export-retention.md`、`docs/feedback-log-export-alignment.md`；AGENTS §5.2
  - 判据：Given 会话装有模型，Then 反馈含 provider／modelId 与推理档位；Given 无可用会话，Then 写
    未上报与原因、不写空模型名；Given 计数键（如 `cache_read_input_tokens`、`usageInputTokens`），
    Then 值保留；Given `refresh_tokens` 或任意未登记 `*_tokens`，Then 值脱敏
  - 证据：`docs/feedback-simplified-flow.md`、`crates/whcode-app/src/feedback.rs`（计划）；
    Check 547

- **FR-846**: 桌面文件关联、数据目录迁移与更新签名：文件关联注册与注销为用户可选、可撤销；
  数据目录迁移带迁移前自动备份、版本校验与失败回滚；自动更新带签名校验，签名不符拒绝安装；
  自动更新默认关闭或显式确认，不静默联网
  - 依据：任务书 v6 TB-19；`docs/desktop/log-export-retention.md`、
    `docs/desktop/open-file-with-zcode.md`、`docs/desktop/configurable-data-directory.md`；NFR-218
  - 判据：Given 关联注册或注销，Then 无残留且可恢复；Given 迁移失败，Then 回滚到原目录且备份
    可查询；Given 更新包签名不符，Then 拒绝安装并提示
  - 证据：`docs/desktop/log-export-retention.md`、`docs/desktop/open-file-with-zcode.md`、
    `docs/desktop/configurable-data-directory.md`、`crates/whcode-platform`（计划）；Check 548

- **FR-847**: 手机远控一键更新远端与事件推送：远端 ZCode Server 过旧（`upgradeTarget: "server"`）时，
  手机可经 `remote-projects.updateHost({id, force?, expectedTarget?})` 触发与桌面设置页同一条更新链；
  远端有运行中任务时返回 `running-tasks` 与 `expectedTarget`，用户确认后以 `force: true` 加同一
  `expectedTarget` 重试；目录新增 `canUpdateServer` 与 `errorCode` 能力声明，旧桌面缺字段按不支持
  处理；移动远控与云端能力为可选、默认关闭，登记不排期，不进入验收结论
  [polarity=conditional；登记不排期，验收判据为“未启用不开放监听端口、不进入验收结论”，见 Check 549]
  - 依据：任务书 v6 TB-19；`docs/web-remote-control/mobile-remote-host-update.md`、
    `docs/web-remote-control/mobile-event-push.md`；ADR-013；NFR-218
  - 判据：Given 远端有运行中任务且未确认，Then 更新被守卫拒绝并返回 `running-tasks`；Given 同一
    `expectedTarget` 确认重试，Then 更新完成并重新连接；Given Host 非远端过旧或已移除，Then 分别
    回 `update-unavailable` 与 `host-not-found`；Given 远控未启用，Then 不开放监听端口且既有通道
    保持回环默认
  - 证据：`docs/web-remote-control/mobile-remote-host-update.md`、
    `docs/web-remote-control/mobile-event-push.md`、`crates/whcode-ssh`／`crates/whcode-web`
    （计划）；Check 549

- **FR-848**: i18n 语言集收敛：在既有十三套基础上补齐 ZCode 4.2 十套中 WHCode 缺的 pt-BR、id-ID、
  tr-TR 三套，键集与既有目录一致；系统语言归并规则对齐（`zh*` 归 zh-CN、`pt`／`pt-BR` 归 pt-BR
  而 `pt-PT` 归 en、`id*`／`in*` 归 id-ID，其余落 en）；ZCode 暂不提供阿拉伯语，WHCode 既有的
  ar／ur／bn 与 RTL 保留为有意的超集，不因对齐而删除
  - 依据：任务书 v6 TB-19；`docs/i18n/ui-locales.md`；NFR-218
  - 判据：Given 新增三套，Then 十六套目录同键同步、`i18n-po --check` 通过；Given 系统语言为 pt-PT，
    Then 解析为 en 而非 pt-BR；Given 阿拉伯语与 RTL，Then 既有镜像与方向注入不回退
  - 证据：`docs/i18n/ui-locales.md`、`crates/whcode-domain` i18n 模块（计划）；Check 550

- **FR-849**: 自动化与插件市场主视图顶栏：这两个主视图复用同一条 48px 顶栏且不渲染工作区顶栏，
  面包屑在左、按钮区在右并标 `no-drag`（其余区域可拖动）；桌面三个平台都显示帮助按钮，Windows
  与 Linux 另显示自绘窗控（最小化、最大化／还原、关闭），macOS 由系统绘制红绿灯不显示自绘窗控；
  侧栏收起时按统一函数让出左上角浮层安全区；Web 与手机远控不渲染这条顶栏
  - 依据：任务书 v6 TB-19；`docs/automations-main-window-drag-region.md`
  - 判据：Given 自动化或插件市场主视图，Then 顶栏存在且窗控可最小化、最大化与关闭；Given 侧栏
    收起，Then 面包屑让出安全区且不压住浮层；Given Web 或手机远控，Then 不渲染该顶栏与该组按钮
  - 证据：`docs/automations-main-window-drag-region.md`、`crates/whcode-gui`（计划）；Check 551
  - 依据：任务书 v6 TB-19；`docs/automations-main-window-drag-region.md`、
    `docs/coding-plan/overseas-credits-pack-prototype.md`；NFR-218／219
  - 判据：Given 主视图，Then 顶栏摘要与实测运行态一致且刷新不阻塞交互；Given 危险动作，Then
    显式确认并落审计记录；Given 云端能力未启用，Then 不发起外部请求
  - 证据：`docs/automations-main-window-drag-region.md`、
    `docs/coding-plan/overseas-credits-pack-prototype.md`、`crates/whcode-app`（计划）；
    Check 551

- **FR-850**: ZCode-first 差异许可证登记表：任何与 ZCode 4.2.0 的用户可见差异必须持有许可证，登记
  面、维度（L1—L5）、类别（铁律与平台约束、硬件必需、无障碍与国际化、经用户批准）、依据、代价、
  承担者、复审触发与失效条件；无许可证的差异一律删除；登记表是受校验产物，现有“有意差异”必须
  重新申领
  - 依据：ADR-131 §2.2；任务书 v7 TB-21；`docs/matrices/zcode4-ui-parity.md`
  - 判据：Given 一条差异，Then 登记表有其许可证且字段完整；Given 无许可证或类别非法，Then 契约
    测试失败；Given 现有 8 条有意差异，Then 每条有保留或降级的结论
  - 证据：`docs/matrices/ui-difference-licenses.md`、`tests/contract`（计划）；Check 553

- **FR-851**: 面级矩阵 v2 与五级一致性判据：UI 对等矩阵以“前端 × 面”为行，逐行登记 ZCode 证据、
  四端锚点与状态、许可证、目标 FR／任务／Check 与“部分”批次号；一致性按 L1 结构、L2 状态、
  L3 交互、L4 视觉（含布局度量）、L5 行为五级判定，证据绑定基线并区分端类型；四态优先级为
  已对齐（仅剩许可差异）、部分（存在未许可缺口）、有意差异（整面不提供且许可）、缺（无锚点）；
  `feature-parity.md` 的“部分”术语统一为“已排除”
  - 依据：ADR-131 §2.3／§2.4；任务书 v7 TB-21／TB-28；ADR-032
  - 判据：Given 矩阵任一行，Then 有 ZCode 证据与四端状态；Given 状态为“部分”，Then 有有效批次号；
    Given 证据对应的基线或代码已变，Then 证据失效；Given 两矩阵术语未统一，Then 门禁失败
  - 证据：`docs/matrices/zcode4-ui-parity.md`、`docs/matrices/feature-parity.md`、
    `tests/contract`（计划）；Check 554

- **FR-852**: ZCode 参照工装：以 `whcode-dev` 的 Rust 研究子命令驱动安全无头浏览器，对
  `local/zcode-src` 的 4.2.0 UI 采集结构快照、状态夹具与交互记录；原始抓取只入 `local/`，提炼规格
  入 `research/zcode4-comparison/`，上游代码与资产不得进入 `crates/` 或测试夹具；采集环境固定
  浏览器、视口、字体、语言、主题并关闭动效；不作产品依赖与 CI 硬门禁
  - 依据：ADR-131 §2.6；任务书 v7 TB-21；ADR-107
  - 判据：Given 采集，Then 记录浏览器版本、视口、主题与时间；Given 依赖账户或云的状态，Then 标
    `[待验证]` 不伪造；Given 上游 commit 变化，Then 重采
  - 证据：`research/zcode4-comparison/`、`crates/whcode-dev`（计划）；Check 555

- **FR-853**: 构建缓存、依赖产物与垃圾清理统一治理：以单一配置驱动的 `whcode-xtask clean`／`cache` 引擎管理
  构建产物、工具链缓存、DuckDB 载荷缓存与测试临时残留；默认 dry-run、`--apply` 才删除、`--record` 留证据；
  旧 `--scope` 取值与 `cache report`／`prune` 保持兼容；缓存根、策略模式、年龄阈值可通过参数／环境变量／
  外部规则文件覆盖，不硬编码；当前锁定工具链与当前 DuckDB 版本永不进删除集；输出区分删除失败、受保护跳过
  与阻塞，不以误判阻塞正常调用
  - 依据：ADR-147、ADR-109 修订、ADR-118 修订、NFR-226；标准参照 ISO/IEC/IEEE 12207:2026 配置管理过程与 ISO 10007:2017
  - 判据：Given 无活跃编译进程、Then `cargo run -p whcode-dev --bin whcode-xtask -- clean --scope temp --apply` 正常执行；
    Given `cache report --json`、Then 输出包含 target 体积、工具链缓存与 DuckDB 归档的可归因字段；
    Given 旧命令参数、Then 行为兼容且退出码语义不退化
  - 证据：`crates/whcode-dev`、`docs/adr/ADR-147-cache-build-cleanup-governance.md`、`docs/analysis/audit-2026-12-30-comprehensive.md`；Check 556

- **FR-854**: 全仓审计去 hack 与测试临时资源治理：测试临时目录经共享 RAII 守卫在作用域结束（含 panic 展开）
  自动回收，根目录可由环境变量或参数覆盖；`whcode-xtask` 使用标准 Cargo 布局与共享库，不再以重复 `#[path]`
  绕行；构建版本信息结构化输出，CI 缓存键与 DuckDB 版本引用单一事实源；既往放宽的行数门限与性能测试门限
  按实测证据收口；不触碰未授权删除范围的本地数据
  - 依据：ADR-147、ADR-109、ADR-082、NFR-215、NFR-223
  - 判据：Given 测试使用 `TempDir` 守卫、Then 作用域结束目录已删除且生产构建不启用该特性；
    Given `whcode-xtask build-info --json`、Then 输出所含版本字段与仓库单一事实源一致；
    Given `arch-check`、Then `whcode-tui` 无 `max_file_lines` 覆写且 `src/bin/xtask/main.rs` 根已登记
  - 证据：`crates/whcode-platform/src/testing.rs`、`crates/whcode-dev`、`docs/analysis/audit-2026-12-30-comprehensive.md`；Check 557

### 非功能需求（任务书 §5，摘要）

- **NFR-101—107**（可移植性与可维护性）：无未经封装的平台专有假设（差异集中于平台层）；平台依赖以 feature 隔离；持久化结构有 schema 版本、迁移与降级/备份说明；崩溃恢复不静默丢失已确认关键事件；核心逻辑/数据库写入/UI 渲染/子进程运行时隔离；指标可经 CUI JSON 导出；所有不兼容行为与能力限制可查询
- **NFR-201—210**（内存与 CPU 候选预算，M0 后冻结或修订）：

| 编号 | 候选指标 | 初始目标 |
|---|---|---|
| NFR-201 | 主进程空载 RSS | ≤ 35 MB |
| NFR-202 | 单会话活跃 RSS | ≤ 80 MB |
| NFR-203 | 长历史会话切换后 RSS 增量（10 万事件，切换 20 次） | ≤ 10 MB |
| NFR-204 | 5.5 小时 RSS 斜率（ADR-033；判定按 ADR-025 组合判据，2026-10-26 批准） | ≤ 0.5 MB/h |
| NFR-205 | TUI 空闲 CPU | ≤ 0.5% 单核 |
| NFR-206 | LLM 流式期间 CPU | ≤ 8% 单核 |
| NFR-207 | 会话切换响应（10 万事件） | ≤ 200 ms（p50/p95/p99） |
| NFR-208 | 任务概览查询（1 万任务） | p95 ≤ 50 ms |
| NFR-209 | 历史单页查询 | p95 ≤ 30 ms |
| NFR-210 | 事件写入吞吐（候选） | ≥ 2,000 条/秒 |

- 测量纪律：必须记录 OS、硬件、编译类型、工具链、数据库版本、数据规模、采样窗口与脚本；不同平台结果不混为一组平均值
- **NFR-211—215（2026-10-21 新增项目优先序；候选目标，M1 冻结数值）**：
  - NFR-211 资源占用：内存、GPU、线程、句柄四类占用必须可测量；新增任何固定占用（每会话、每前端、每连接）必须经 ADR 批准；空闲态不得随会话数线性增长
  - NFR-212 GPU 纪律：默认不创建 GPU 上下文；视觉效果仅在显式启用时使用，最小化/不可见期间不得持有 GPU 资源（与 FR-617 配套）
  - NFR-213 安全优先：默认回环监听、追踪 `redacted`、最小权限、凭据不落日志与事件；任何放宽必须经用户批准并写入 ADR
  - NFR-214 BSD 代码兼容与工具链：平台分支仅限 `whcode-platform`；非平台 crate 保持 BSD 交叉检查通过；不使用任何 GNU 工具链（D-01 修订）；不改变 ADR-013 的验收范围
  - NFR-215 内存安全与 Rust 实践（2026-11-30 升为全局编程要求，任务书 v3.1 TB-05）：自有 crate 的普通 Rust 代码一律通过 workspace lints 设置 `unsafe_code = "forbid"` 并由契约测试校验继承；禁止 `mem::forget` 主动泄漏；队列、缓冲与缓存必须有界；文件、套接字、线程等句柄遵循 RAII 并有释放测试；汇编例外仅按 ADR-015 执行（独立 crate/模块、安全包装、跨平台回退与差分测试）；第三方依赖内部的 unsafe 不在自有代码承诺内，以版本锁定、依赖记录与最小特性控制风险；clippy 默认组（`all`）零告警
  - NFR-216 并发设计先行：线程、调度、锁、无锁结构、内存序、共享缓存与异步运行时必须先有并发设计档案并通过 G2；档案含不变量、线性化点、内存序、进展保证、数据所有权、失败模式、验证计划、回退方案与文献依据；禁止以原型先行代替设计；完成判据是可判定性，不以工时衡量
  - NFR-217 性能优化与汇编例外：内存/CPU 优化必须按“测量→定位→建模→设计→实现→复测→归档”执行，报告分位数与副作用；汇编仅在测量证明热点且安全 Rust 与算法优化不足时允许，须独立 ADR、代码隔离、安全包装、跨平台回退、差分测试与安全评审
  - NFR-218 自由与退出权：用户可随时导出全部数据、离线使用核心能力、撤销默认值；不得以私有格式、隐藏导出、强制账户或强制联网制造退出成本；退出路径必须与进入路径同样可用并进入验收
  - NFR-219 安全反教条：每项安全措施必须附威胁模型、攻击面、证据、代价（可用性/性能/隐私）与失效条件；不得以“最佳安全实践”“行业标准”或检查清单替代威胁分析与可复现验证；默认拒绝、最小权限、回环监听、`redacted`、凭据不落日志是当前和解，变更走 ADR
  - NFR-220 不伪造与未知显式：工具、模型与代理不得编造命令结果、文件内容、外部事实或史料；未知、失败、不可验证必须显式标 `unknown`/`[待验证]`；工具输出须保留原始来源与可复现命令；LLM 生成内容不得作为唯一证据
  - NFR-221 反进步叙事与测量程序：不得以主流采用、星数、下载量、社区共识或版本号作为正确性/进步证据；技术演进不得写成必然进步史；性能与安全结论须来自可复现程序（环境、参数、分位数、交叉验证），程序合法性高于工具
  - NFR-222 用户友好、反苦难与文档时效：错误信息必须可操作、不责怪用户；不得以 RTFM、苦难或加班作为设计或贡献证据；默认显示进度与可取消；文档与 ADR 必须标注假设、适用范围与复审日期；知识会过时，禁止“永恒真理”式表述
  - NFR-223 并发优先（2026-11-30 全局要求，ADR-106）：相互独立、无数据依赖、无顺序要求的工作默认并行；CPU 使用固定大小工作线程池（默认 `min(可用核数, 8)`），I/O 并发上限显式；禁止无界 `spawn`、每会话常驻线程与无界队列；并行批次有父作用域、取消、超时、错误传播与顺序重排；新增或重写的并发面按 NFR-216 交档案，按 NFR-217 测量；不达标即回退
  - NFR-224 净室复刻与证据（2026-11-30，ADR-105）：ZCode 4.0 对齐只采行为规格与结构证据，不复制目标代码、品牌资产与文案；每个对齐面必须有 ZCode 证据路径、WHCode 锚点、四态登记与可复现测试；未登记差距不得宣称已对齐；有意差异必须写理由、代价、承担者与复审触发
  - NFR-225 工具链语言边界（2026-11-30，ADR-107）：构建、测试、门禁、诊断、清理、打包、发布与审计工具一律 Rust；仓库内不得有被执行的 Python；CI 不安装 Python；允许 Rust 工具面、DuckDB CLI 数据面与 Shell／PowerShell 胶水三类执行者；迁移期未完成的 Python 路径登记缺口，不得写成已实现
  - NFR-226 构建体积与缓存预算（2026-12-01，ADR-109）：dev profile 使用 `line-tables-only`、release 去符号；release 主程序 ≤ 40 MiB；每个检出单一 `target/`；CI 缓存键含 rustc／三元组／`Cargo.lock`／feature；`target/` > 60 GiB、TEMP `whcode-*` > 200、任务收口或发布前必须清理；清理默认 dry-run、显式 `--apply` 并留证据；不引入未批准的缓存层

### Key Entities *(include if feature involves data)*

- **工作区（Workspace）**: 配置、数据库、任务产物和运行时状态的持久化边界；一个工作区默认对应一个数据库文件（ADR-001）
- **会话（Session）**: 一次可恢复的智能体交互上下文；元数据不含完整历史
- **任务（Task）**: 有标识、依赖、状态、验收条件、重试计数和阶段归属的工作单元；支持父子层级
- **产物（Artifact）**: 规范、计划、任务列表、分析报告、代码差异、测试报告或收敛报告；带解析器版本与校验标记
- **事件（Event）**: 不可变记录；工作区内 seq 唯一单调递增；带 request/session/task/tool_call 关联 ID 与持久化等级
- **消息（Message）**: 会话内按角色与游标组织的对话内容；超大正文可分块存储
- **上下文窗口（Context Window）**: 摘要与原文范围的关系记录（窗口起止 seq、token 总量、摘要引用）
- **检查点（Checkpoint）**: 增量状态差分、产物引用、消息游标和外部操作标记
- **工具执行（Tool Execution）**: 执行意图、状态（含 unknown）、输入哈希、输出与副作用凭证引用
- **审计（Audit）**: 强制放行、权限敏感操作和清理的强制记录；不随普通会话 TTL 自动清除
- **运行时（Runtime）**: 名称、能力等级、后端、版本、安装状态与 payload 路径；执行记录含指纹、退出码、时长与输出引用
- **Schema 迁移（Migration）**: 版本、应用时间与校验和；可审计且不可重复误执行

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 10 万事件会话的切换只返回元数据、概览与有界活跃尾部，分页游标无重复无遗漏（V-101）
- **SC-002**: 1 万任务数据集下任务概览查询报告 p50/p95/p99，且满足 M0 冻结后的性能预算（V-102）
- **SC-003**: 客户端断线重连后按游标补拉事件，关键事件零丢失，任何内容采样/脱敏均有可查询标记（V-103）
- **SC-004**: 已确认事务在进程终止与重启后状态与关键事件一致（V-104）
- **SC-005**: 在步骤边界、外部操作前/后与结果登记前注入崩溃，恢复状态符合“意图—执行—登记”协议，不确定操作标记 unknown（V-105、V-307）
- **SC-006**: 同一幂等键重复提交不产生重复任务或重复登记（V-106）
- **SC-007**: 清理/压缩操作保护活跃会话；compact 副本校验成功后方切换文件（V-107）
- **SC-008**: 同一组业务命令在 TUI/CUI/Web 三端的最终状态、权限与错误码一致（V-109）
- **SC-009**: 默认配置下 Web 仅监听回环地址、追踪默认脱敏、运行时子进程不泄露凭据（V-110）
- **SC-010**: 违反强制约束的产物不能通过门禁；Constitution 变更有版本和审计（V-201）
- **SC-011**: 未解决的高优先级澄清项使 Plan 转换被拒绝（V-202）
- **SC-012**: 遗漏需求、孤儿任务、无效引用、循环依赖与未覆盖验收项可被 Analyze 检出（V-203）
- **SC-013**: 解析连续两次纠偏失败后任务进入 blocked，错误与原始产物可查询（V-204）
- **SC-014**: 未满足或未测试的验收条件生成差异报告，不得标记成功收敛（V-205）
- **SC-015**: 人工放行审计包含执行者、理由、跳过项与产物版本（V-206）
- **SC-016**: 任意前端显示同一阶段、门禁结果与产物版本（V-207）
- **SC-017**: 关闭全部可选运行时的默认构建中主程序仍可运行，差异按实际文件与 RSS 报告（V-301）
- **SC-018**: 受限 JS、Python、Windows Git Bash 通过各自固定测试集；未经覆盖的能力返回结构化错误并声明限制（V-302、V-303、V-304、V-306）
- **SC-019**: 任务超时后子进程及子进程树按平台策略清理，stderr 尾部保留且状态可恢复（V-305）
- **SC-020**: 候选发布版本通过 5.5 小时稳定性测试（ADR-033）并产出规定指标时间序列报告（§11.5）
- **SC-021**: M0 结束时平台矩阵与候选性能预算正式冻结，或经 ADR 记录修订（V-006、V-007）
- **SC-022**: 前端新增能力未在登记表登记即对等门禁失败；登记为预留的能力在任一端调用均返回结构化 `not_supported`（CUI 退出码 55／Web HTTP 501），而非 404 或静默成功；对等门禁正负用例与行为等价夹具全绿（V-112）

## Assumptions

- **状态基线**：本 spec 为需求基线候选；M0 通过前平台与性能承诺不冻结（任务书 §0、§12.1）
- **TUI 非交互退出（M0）**：TUI 不得在 stdin 非交互（管道／重定向）时进入事件循环，无参数启动必须立即退出且退出码为 0，避免自动化环境挂起；验收判据见 `checklist.md` Check 226，证据由自动化冒烟的 `graceful_exit_on_closed_stdin` 用例采集（一次性本机脚本，不入库）
- **用户故事↔里程碑映射**为本轮工程决策：US-n ↔ M-(n-1)；任务书里程碑范围未被改动
- **待决策事项 D-01—D-14** 以任务书建议默认值与后续决策进入对应决策点：首版优先 x86_64（D-01）；单库单工作区（D-02）；Web 为独立 UI（D-03）；SSH 公钥+受限入口（D-04）；追踪默认 redacted（D-05，M1）；性能硬指标 M0 冻结（D-06）；运行时独立 payload（D-07，M8 前）；首版不宣称完整 Node.js（D-08，M8 前）；Python 先验证子进程协议（D-09，M8 前）；独立 db compact（D-10，M1）；默认系统分配器（D-11，M9）；P1 运行时不阻塞首个可用版本（D-12，M0）；平台承诺修订（D-13）；平台范围收敛（D-14）
- **验收环境**：本轮只需 Windows 11 amd64 的真实构建/测试环境（已取得）；FreeBSD 现为完整平台证据通道（硬门禁，会红，不作验收结论）；NetBSD 随 CI 自动运行（仅证据、不阻断）；OpenBSD/DragonFly 仍按 ADR-013 延后（手工占位）；恢复任一平台时必须具备该平台真实环境并补齐证据，不得以交叉编译代替运行验证（G-01）
- **D-01 修订**：Windows 验收使用 `x86_64-pc-windows-gnullvm`（ADR-073，2026-11-14 用户指令），**不使用任何 GNU 工具链**（gnullvm 的 ABI 前缀为 GCC 兼容，但工具链是 LLVM 系列：rustc ＋ llvm-mingw 的 clang／lld）；实测 rustc 1.99.1、MSVC 14.44.35207、Windows SDK 10.0.26100.0。`rust-toolchain.toml` 仅锁版本号 `1.99.1`；host triple 由各平台 runner 默认值决定，本机用目录级 `rustup override` 选 msvc（不入库）——**再修订（2026-11-14，ADR-069）**：锁定版本号升至 `1.100.0`（上游发布 2026-11-12，实测 `0ef1bc386 2026-11-09`），其余口径不变——**再修订（2026-12-26，ADR-069／ADR-141）**：锁定版本号升至 `1.101.0`（上游 2026-12-24 发布），llvm-mingw 升 `20261215`；**MSVC 工具链通道淘汰**，ARM64 改 aarch64-gnullvm 原生宿主，`*msvc` 仅作 DuckDB 载荷标识保留（详见 `docs/adr/ADR-141-llvm-native-toolchain-ironlaw.md`）
- **DuckDB 分发策略**：采用官方预编译动态库，不源码构建；`crates/whcode-dev`（不链接 DuckDB 的 Rust 构建前置）校验 SHA256 后解包到 `vendor/duckdb/2.0.1/`，`.cargo/config.toml` 注入 `DUCKDB_LIB_DIR`，Windows 由 `crates/whcode-store/build.rs` 复制 `duckdb.dll`；运行期引擎版本实测 `v2.0.1`，crate 精确锁定 `=1.20001.0`（详见 `docs/adr/ADR-DB-BUILD.md`、`ADR-034`）；数据库工具链只允许 DuckDB CLI 与 Rust，Python 数据库工具已淘汰（TB-02／TB-03，2026-11-30）
- **平台范围收敛（ADR-013）**：唯一验收目标为 Windows 11 `x86_64`（`x86_64-pc-windows-gnullvm`，ADR-073）；**不考虑任何 32 位平台**；FreeBSD 为完整平台证据通道（硬门禁，2026-10-31 用户指令，不作验收结论）、NetBSD 随 CI 自动运行（仅平台证据、不阻断）、OpenBSD/DragonFly 仍延后（手工占位）——保留代码、文档与 CI 定义，但不作为验收目标，恢复须新 ADR 并补齐完整证据链（构建、数据库冒烟、依赖记录、性能分位数、客户端/服务端证据）。延后不等同于“已支持”或“已放弃”
- **平台承诺修订（ADR-011）**：OpenBSD 与 DragonFly BSD 移出原生安装目标，改由内置 SSH 客户端（FR-611）控制；该方向仍有效，但按 ADR-013 延后，不进入本轮验收
- **自由与安全基线**：不替用户定义善、道德或自由；退出权、完整导出、离线核心能力与默认值可撤销进入验收；安全措施按威胁模型与证据评估，不以“最佳实践/合规”结项（NFR-218/219、Task T146、Check 244—245；详见 `docs/guides/philosophy.md` §10）
- **一刻哲学基线**：`docs/guides/yike-philosophy.md` 记录来源与工程翻译；不伪造/未知显式、反进步叙事、用户友好与文档时效作为设计与验收判据（NFR-220—222、Task T147、Check 246—248）
- **性能与并发策略**：多线程并发禁止原型先行；设计前至少研读 3 篇一手文献并提交并发设计档案；汇编仅按 ADR-015 例外使用；详见 `docs/guides/performance-and-concurrency.md`（NFR-216/217、Task T145、Check 241—243）
- **项目哲学基线**：`docs/guides/philosophy.md` 是设计与过程的方法论总纲；形式主义审查、正负和解、三重时间依据与 0 信任原则适用于 G0—G5，不得以“最佳实践”名义跳过证据（Task T144、Check 240）
- **范围外**（任务书 §1.3）：全功能代码编辑器、完整 LSP、调试器与 IDE 插件市场；多租户 SaaS 与计费；移动端原生应用；DuckDB 以外的默认持久化后端；主进程内执行任意不受信任脚本；**任何 32 位平台**
- **显示适配边界**：终端应用不能直接控制墨水屏驱动器的全刷/局刷模式，也不能直接调度 GPU；FR-613 对 TUI 的可交付承诺是“事件驱动重绘 + 静态布局 + 主题纯色”，对墨水屏残影与 OLED 烧屏的物理层缓解由终端模拟器与系统承担，spec 只承诺不加剧（无周期性全量重绘、无固定高亮闪烁元素）
- **宪法（Constitution）**：`.specify/memory/constitution.md` 当前为未批准的模板占位；本 spec 的治理约束以任务书 §2 的冻结 ADR-001—014 与 §0 规范用语为准，宪法文件待项目正式批准后替换
- **上游 Spec Kit 兼容**：WHCode 的 SDD 工作流与上游概念/产物兼容，但不假定上游某一版本的命令、模板或插件为稳定 API（§4.3）
