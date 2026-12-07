# 任务书：剩余对齐任务分组执行（v5，2026-12-02）

- **立项编号**：`specs/003-alignment-execution`（ADR-110；主账本协调任务 T459，
  验收点 Check 531）
- **基线**：任务书 v3＋2026-11-30 修订（TB-01—TB-05）、v4＋2026-12-01 修订（TB-06—TB-14）、
  ADR-105—110
- **定位**：本任务书把**剩余对齐任务**（T439 收尾、T442 剩余、T443、T445 剩余、T446 剩余、
  T447—T457）编为五个任务组。主账本仍是 `specs/001-whcode-harness/tasks.md` 与
  `checklist.md`；本目录只做执行编排，不设第二账本、不复制完成状态。
- **用户指令（2026-12-02）**：立项编号任务书及其 specs 四件套；分为可并行会话开发的
  3—5 个任务组；最后一个任务组不并行，负责全量复核、收尾、补遗结束。

## 1. 分组与编号

| 组 | 名称 | 主账本任务 | 可并行 | 交付边界 |
|---|---|---|---|---|
| G1 | 投影事实源收尾 | T439 剩余 | 是 | Web 产品前端消费投影行；UI 负极性端到端 |
| G2 | 工作台组织态与分屏 | T442 剩余、T443 | 是 | 未读／草稿／文件变更摘要／通知路由／Web 写面；1—4 pane 与布局持久化 |
| G3 | 设置与预览 | T445 剩余、T446 剩余 | 是 | 设置项全量与撤销；Web／Office／PDF／图片预览与内联 diff 折叠 |
| G4 | 能力面与并发 | T447—T455 | 是 | Goal、动态工作流、技能／Hook、自动化、远程分享、供应商、多模态、反馈；并发执行器收口 |
| G5 | 收尾（不并行） | T456、T457 剩余、T459 | 否 | 全量复核与重写、工具链迁移余项、CI／Code Scanning 回填、账本与矩阵收口、补遗结束 |

组内分解编号（`G1-01` 等）只在本目录 `tasks.md` 使用，**不是**主账本任务号。

## 2. 各组目标与判据

### G1 投影事实源收尾（T439 剩余）

- **目标**：Web 会话页从平铺消息切换为投影行消费；快照／resume／delta 在浏览器侧按
  `epoch`／`seq` 应用；UI 不自行推导 turn 结束状态。
- **判据**：投影帧被前端消费（快照原子替换、迟到帧丢弃、gap 触发 resync）；
  负极性端到端测试（无 `TurnFinished` 时 UI 不显示完成）；无 JS 历史仍可读；
  前端预算不破；GUI 不改（不引入 WebView）。
- **边界**：只改 `crates/whcode-web/frontend/*` 与 `whcode-web` 投影相关路由；
  不改 `whcode-app::projection` 既有语义（冻结面）。

### G2 工作台组织态与分屏（T442 剩余、T443）

- **目标**：未读与草稿持久化并可撤销；文件变更摘要与通知路由；分屏 1—4 pane、
  布局持久化、焦点路由，关闭 pane 不停止会话。
- **判据**：未读／草稿有迁移与审计；分屏布局恢复、连接按 topic 复用、焦点唯一；
  大量会话／任务分页有界；GUI 全程 iced 原生。
- **边界**：store 迁移号从 **0020** 起；`whcode-app` 会话／任务命令与 `whcode-gui`
  工作台布局；Web 只接写面，不承担 GUI。

### G3 设置与预览（T445 剩余、T446 剩余）

- **目标**：设置项默认可见、可改、可撤销、可持久化（外观、供应商、快捷键、插件／Hook／MCP、
  证书与字体）；预览覆盖 Web、Office／PDF／PPTX、图片与内联 diff 折叠。
- **判据**：设置项与撤销有测试；预览类型白名单、路径越界拒绝、大小上限、脱敏；
  桌面端无 WebView；双端语义一致或显式差异登记。
- **边界**：迁移号从 **0030** 起；`whcode-gui` 设置／预览面与 `whcode-app` panels；
  Web 预览只作 Web 产品能力。

### G4 能力面与并发（T447—T455）

- **目标**：Goal／计划模式、动态工作流与子代理、技能与 Hook、自动化、远程分享、供应商
  与 Coding Plan、多模态、反馈诊断；全局有界执行器覆盖剩余面。
- **判据**：每项有 FR—Check 映射与失败路径；默认关闭、可撤销、有界；并发改动附设计档案与
  同夹具测量，不达标即回退。
- **边界**：新增模块优先；共享注册表（命令面板、路由、i18n）只追加；依赖变更先走 ADR。

### G5 收尾（不并行）

- **目标**：T456 的 17 crate 四级复核与重写；T457 余 23 个 Python 脚本迁移与 CI 切换；
  全量门禁、CI／Code Scanning 回填、账本与矩阵收口；补遗结束。
- **判据**：全量 `cargo test --workspace`、`fmt`、`clippy -D warnings`、`docs-style`、
  `traceability`、`counts`、`eol`、`i18n-po --check`、`coherence end --strict` 全绿；
  Python 执行路径清零（或登记缺口）；CI 证据可定位；账本计数与声明一致。
- **追加要求（2026-12-03 用户指令，暂不执行）**：仓库内**自有 Rust 源代码及其注释**
  不得出现 `zcode` 字样（含 `zcode`／`ZCode`／`ZCODE` 与混合大小写变体），一律按原大小写
  改为 `whcode`／`WHCode`／`WHCODE`。范围为 `crates/**/*.rs`、`tests/**/*.rs` 及构建／
  工具源码与注释（含 `build.rs`、示例、`whcode-dev` 工具）；历史文档、ADR、CHANGELOG、
  i18n 文案与外部基线引用不在替换范围，外部上游名称（若为真实第三方）不得改写。
  验收：`rg -ni "zcode" crates tests` 零命中；新增 Rust 契约 `source_no_zcode`（含植入
  样本失败路径）；替换后 `cargo fmt --all --check`／`clippy -D warnings`／全量测试全绿，
  行为不变、无接口语义变化；证据落 `artifacts/`。**状态：已执行（2026-12-05）**——
  `source_no_legacy_brand` 契约通过，行级豁免 3 条；前端资产（CSS/HTML）注释引用设计基线
  不在 .rs 契约范围（详见第 8 节 G5-06）。
- **启动条件**：G1—G4 全部合入且各自门禁通过；启动后不再接受 G1—G4 的功能变更。

## 3. 并行协议

1. **文件所有权**：各组只改本组清单内文件；共享文件（主账本、`AGENTS.md`、`Cargo.toml`、
   i18n 目录、命令面板注册表、Web 路由表、`surface_map`）只追加，不重排。
2. **迁移号**：G2 0020—0029、G3 0030—0039、G4 0040—0049；越界即冲突，协调者裁决。
3. **i18n**：只追加；键前缀 `gui.workspace.*`（G2）／`gui.settings.*`（G3）／
   `gui.capability.*`（G4）；同键冲突以后合入者改名。
4. **接口冻结**：`ProjectionSnapshot`／`ProjectionDelta`／`ProjectionStore` 与
   `FrontendCommand` 既有变体不改语义；扩展只新增。
5. **提交纪律**：每组小步提交，消息写组号；账本进度行只追加本组条目；
   每组自跑本组测试与门禁，G5 复核全量。
6. **冲突处理**：同一文件两组同时改动 ⇒ 停止该文件，协调者按 ADR-110 §5 复审所有权。

## 4. 执行顺序

```text
G1 ─┐
G2 ─┼─ 并行 ──> 合并窗口 ──> G5（不并行）
G3 ─┤
G4 ─┘
```

合并窗口只做集成修复与冲突消解，不开新功能面；G5 启动后进入收尾冻结。

## 5. 非目标

- 不复制 ZCode 的 TypeScript／Electron 实现与品牌资产；
- 不以 Web 前端替代桌面 GUI（ADR-026）；GUI 只允许 iced 原生；
- 不新增 32 位平台、GNU 工具链或网络默认开启；
- 不引入无界并发、每会话常驻线程或无界队列；
- 不把“计划中的组”表述为“已交付”。

## 6. 三重时间与复审

- **过去来源**：任务书 v3／v4 与 TB-01—TB-14；ADR-105—109；2026-12-02 账本核对。
- **现在证据**：`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts`、
  `docs/matrices/zcode4-ui-parity.md` 四态分布、各组批次提交。
- **将来失效条件**：分组数变更、并行冲突频繁（同批次 ≥3 次）、ZCode 4.0 基线更新、
  验收平台变化。
- **复审触发**：`counts` 与 `traceability` 不一致；G5 全量门禁因接口冲突失败；
  用户指令调整分组。

## 7. 完成定义（补遗结束）

G5 完成且以下同时成立：

1. 主账本 T439—T457 的剩余条目全部勾选或显式登记缺口；
2. Check 511／514—526 全部有取证或登记缺口，计数声明与实际一致；
3. 全量门禁通过，CI 与 Code Scanning 证据回填（不可用则写“阻塞”）；
4. Python 执行路径清零或按 `docs/guides/rust-toolchain-policy.md` 登记；
5. 矩阵无未登记差距；CHANGELOG 覆盖全部批次；
6. 源代码与注释零 `zcode` 字样（G5-06，2026-12-03 用户指令），`source_no_zcode` 契约通过；
7. 本任务书状态改为“已完成”，并在 `specs/003-alignment-execution/checklist.md` 留下证据。

## 8. 执行状态（2026-12-02）

- **总状态**：**已完成（2026-12-07 收口）**。G1 完成；G2 收口（T442／T443 勾选，
  Check 514／515 `outcome-supported`）；G3 收口（T445／T446 勾选，Check 517／518 保留
  `missing` 的登记缺口：配额面板无数据源、插件市场不排期、mermaid 不引渲染库）；G4 主体
  收口（T447—T455 勾选；T448 事件镜像／UI 徽标、T449 异步 Hook／软链、T450 资源测量登记
  缺口）；G5 完成 T456 复核、Python 迁移主体与 5 脚本登记（`package-windows.py` 于
  2026-12-07 迁为 `whcode-xtask package-windows` 后删除）、CI／Code Scanning 回填、账本与
  矩阵对账。T459 勾选、Check 531 `outcome-supported`。
- **T455 并发测量补证（2026-12-08）**：同夹具 11 轮样本 serial p50＝19 ms／bounded p50＝7 ms
  （中位比约 2.7×）；p95／p99 与资源指标未取得、端到端回退未验证，003 清单 C-G4 的 T455 项
  保持未勾（证据 `artifacts/concurrency-t455-2026-12-08.md`）。
- **G2／T447 收口（2026-12-07）**：CI run
  [47722672948](https://github.com/FreeBSD-Ask/whcode/actions/runs/47722672948)（commit `ac50ec8`）
  platform-verification success——platform-windows、platform-freebsd（硬门禁）、Windows ARM64、
  OpenBSD、DragonFly、measurements 全绿；codeql success。Check 514／515／519 转
  `outcome-supported`；T442／T443／T447 勾选。desktop GUI 探针仍为无交互桌面环境阻塞（登记缺口，
  不阻断 514／515）。
- **G4 工具暴露修正（2026-12-07）**：`spawn_subagent` 此前未进注册表，模型不可触发；已补
  `SpawnSubagent` 与 `registry_with_turn_tools(..., subagents)` 开关（仅 serve 装配暴露，
  Web 同步 turn／CUI／GUI／TUI 不暴露）。T448 剩余：事件镜像、UI 颜色／模型／工具徽标。
- **G2 已取得（2026-12-03，本组自验）**：
  - G2-01：v20 `sessions.last_read_seq`；未读＝游标后事件数，读取层兜底 0；
    `session_read_mark` 审计、撤销回 0；GUI 原生 `•N` 标记与顶栏可撤销动作。
  - G2-02：v21 `session_drafts`；每会话一行、16 KiB 上限、超出拒绝；切换／关闭／窗格
    切换保存，重启恢复；`session_draft` 审计只记字节与清空标记。
  - G2-03：文件变更摘要取前像表路径聚合（最多 8 条，不含正文）；通知队列 8 条有界，
    焦点会话不重复提示。
  - G2-04：Web `POST /api/sessions/read|draft|draft/load` 经同一命令门面，commandId
    幂等沿用；布局为 GUI 专属并登记差异。
  - G2-05：v22 `ui_layout`；1—4 窗格、焦点唯一（标题点击／F6）、启动恢复、关闭窗格
    不发停止命令、单一执行器复用、无新增常驻线程；右侧 side pane 含 Files／Tasks／Diff／
    Terminal 四标签（文件树懒加载＋只读预览，任务与会话 diff 只读快照，diff 渲染 100 行
    上限、复用折叠与脱敏口径；终端为管道式 shell，无 PTY，单会话、行输入、500 行／64 KiB
    有界输出，ADR-115）。
  - G2-06：侧栏分页（14 行／页、末页夹紧、筛选／排序回第一页）、sessions×tasks 字段级
    join（读取层派生 `tasks_total`／`tasks_active`，侧栏 `·进行中/总数`）与草稿 pane
    （未持久，首发输入晋升为正式会话，关闭不删会话）已落地；Web 会话列表同源渲染
    置顶／未读／任务进度、仅未读筛选、置顶分区与分页（T442），side pane Files／Tasks／Diff
    四标签与懒加载文件树已落地，GUI 侧栏按置顶／活跃／归档三段渲染；终端为管道式
    shell（ADR-115，交互式 TUI 不支持）。G2 面内无未实现项；Check 514／515 仍待 CI
    证据。矩阵四态同步。
  - 测试：workspace 40 个测试二进制全绿（本组新增 store 5／app 3／gui 7／web 1）；
    `fmt`、`clippy -D warnings`、docs-style、eol、i18n-po、counts、traceability、
    coherence pre 通过。
- **G3 已取得（2026-12-02，本组自验）**：
  - G3-01：外观（六主题＋恢复默认）、供应商目录入口、字体只读状态；偏好经装配根
    `ui.json`（版本／16 KiB／原子替换）持久化，可撤销。
  - G3-02：用量区沿用 `usage_anchor`；配额无供应商数据源，登记“未取得”（不伪造）。
  - G3-03：`whcode_app::preview` 统一 GUI／Web 白名单与边界；Office／PDF／PPTX 与图片
    委托系统默认应用打开（无 WebView）；Web `GET /api/preview`（surface `view.preview`）。
  - G3-04：diff 默认折叠长上下文并可展开，行文本二次脱敏。
  - G3-05：双端设置差异按矩阵“有意差异”行登记。
  - 测试：gui 67/67、bin `ui_settings` 2/2、app preview 4/4、web preview 路由 1/1、
    platform open 1/1。
- **G3 未取得**：字号、插件／Hook 设置面、供应商能力徽标、配额面板、markdown／mermaid
  与应用内图片渲染、工具卡内联 diff、Web diff 折叠；Check 517／518 保持 `missing`。
- **G3 组验收（2026-12-03）**：`checklist.md` C-G3 五判据已取证或登记缺口（设置项
  可持久化可撤销、用量只读、预览白名单与边界、diff 折叠脱敏与无 WebView、双端差异
  登记），G3 本组收口。
- **G5 已取得**：
  - G5-01：T456 复核表 `artifacts/crate-review-2026-12-02.md`（基线 `4588f8d`：74 个测试
    二进制、1590 passed、0 failed；结论保持 18、重构 0、重写 0、退役 0），主账本
    Check 528 已取证。
  - G5-02：`whcode-xtask code-scanning` 迁入 Rust，`platform-verification.yml` 的
    `code-scanning` job 已切换；2026-12-03 新增 `toolchain-no-python` 防复活门禁
    （4 个工作流登记为迁移缺口，植入样本测试通过），`docs-gates` 除 `coherence` 外
    全部改走 Rust 入口（纯文档推送 run 47062174315／47063425107 实跑 success）；
    `platform-windows` lane 的 9 个门禁步骤同步切到 xtask（run 47076083499 该 job
    success）；`frontend-budget` 子命令迁入（自测与预算判定绿，gzip 量值比 Python 小
    约 1—2% 已登记）；2026-12-04 `check-release` 子命令迁入（发布包 tag／版本／SHA256／
    安装验证记录四方一致），`build-release.yml` 的 1 处 `--write` 与 3 处 `--tag --arch`
    步骤改走 `cargo run … check-release`，发布 job 补装锁定工具链；25 组真实 zip＋tar.gz
    夹具对照用例（含失败路径与 `--record` 越界）stdout 与退出码逐字一致，迁移中修复
    1 MiB 栈缓冲溢出与成功文案路径两处真实缺陷；`check-actions --online`／`--update` 同批
    迁移，`action-audit` job 改走 Rust，真实仓库联网复核通过、`--update` 清单与 Python 版
    逐字节一致；`tui-smoke` 同批迁入（真实 exe 三项全 PASS，报告 JSON 结构逐字段一致），
    Windows amd64／arm64 与 FreeBSD 的 TUI 冒烟步骤改走 Rust；`web-smoke` 同批迁入（ADR-116
    引入 rustls 客户端，信任锚为 workspace 自签证书、hostname 与链校验开启，真实
    `serve --web` 上两版五项全 PASS、stdout 逐字一致、报告 JSON 逐字段一致），Windows 两档
    与 FreeBSD 的 Web 冒烟步骤改走 Rust；`analyze-nfr204` 同批迁入（NFR-204 组合判据；
    同一 `timeseries.jsonl` 夹具上 verdict 文件逐字节一致、`::notice` 与 JSON 逐字一致、
    退出码 0；复刻 CPython MT19937 使 bootstrap 区间逐位对齐），`long-run.yml` 的
    check-workflows／check-actions／analyze-nfr204 三步全部改走 Rust 后该工作流移出迁移
    缺口登记（登记由 4 降至 3）；其余 17 个 Python 脚本未迁（Check 529 保持 missing）。
  - G5-03：CI run [46861399086](https://github.com/FreeBSD-Ask/whcode/actions/runs/46861399086)
    （`88d30da`）、[46880686241](https://github.com/FreeBSD-Ask/whcode/actions/runs/46880686241)
    （`5c21e3c`）与 [47045393633](https://github.com/FreeBSD-Ask/whcode/actions/runs/47045393633)
    （`c9f985e`，含 Windows／ARM64／FreeBSD／measurements）success；CodeQL run
    46861399029／46880686299／47045393475 success；手动 dispatch
    [46886206516](https://github.com/FreeBSD-Ask/whcode/actions/runs/46886206516) 的
    `code-scanning` job（Rust 入口）success（该运行整体 failure 仅因 `coverage-pilot`
    退出码 1，覆盖率 app 89.42%／store 89.70% 低于 90%，与本批步骤无关）；
    `code-scanning` 复核 0 条 open；`requirements-dev.txt` 的 Pillow 升至 13.0.0 修复
    60 条 Dependabot 告警，GitHub 重扫后 open 告警 60 → 0（API 实测）。
  - **并行红项（2026-12-03，非 G5 改动）**：`platform-freebsd` 自 `ccee7cd`（run 47056792565）
    起连续红于 `whcode-app/src/media.rs` 的
    `workspace_path_rejects_parent_dir_escape_and_foreign_roots`（T453 多模态提交
    `ab3c666`；`f577c1e` run 47099934983 仍复现，386 passed／1 failed），系测试用
    Windows 绝对路径 `C:/work/ws` 在 Unix 上被当相对路径，属平台假设问题；`ccee7cd`
    的 `measurements` 曾红于 NFR-201 RSS 36.57 MB（预算 36.0），后续 run
    47076083499／47099934983 已 success。**2026-12-04 已修复**：将
    `workspace_path_rejects_parent_dir_escape_and_foreign_roots` 改用
    `std::env::temp_dir()` 构造平台无关绝对路径（root／inside／foreign 三处），
    本地通过；该修复随 G5 推送 run 47267940134 验证平台两档 success（FreeBSD 待该修复
    推送后复跑）。
  - **docs-gates 通道**：纯文档推送 run
    [47062174315](https://github.com/FreeBSD-Ask/whcode/actions/runs/47062174315)（`fd33583`）
    的 `docs-gates` job success——切到 `whcode-xtask` 的 11 个文档门禁步骤（eol 至
    toolchain-no-python，coherence 仍 Python）在 ubuntu runner 实跑通过；此前两次尝试
    因推送并入并行代码提交未触发该 job。
- **G5-06 已执行（2026-12-05，源码零品牌名）**：自有 Rust 源码与注释（`crates/**/*.rs`、
  `tests/**/*.rs` 及各自 `Cargo.toml`）的 `zcode` 字样按原大小写改为 `whcode`／`WHCode`／
  `WHCODE`；历史文档、ADR、CHANGELOG、i18n 文案与外部基线引用不在范围。契约
  `source_no_legacy_brand`（3 项：零命中、豁免理由齐备、植入样本失败路径）通过，行级豁免
  3 条（旧工作区目录禁令常量、外部克隆目录名、基线矩阵文档路径）。前端资产（styles.css/
  settings.html/index.html）注释引用设计基线不在 .rs 契约范围，按基线出处保留。
  证据 `artifacts/source-no-legacy-brand-2026-12-05.md`。
- **G5-04（2026-12-06，T457 收尾）**：`benchmarks/pr-bench-gate.py` 迁为 `whcode-xtask
  pr-bench-gate`（runner 类别逐字复刻 CPython `platform.platform()` 的 Windows 分支，
  本机 Python 3.15.2 输出 `Windows-11-10.0.26300-SP0` 与 Rust 逐字一致，`--self-test`
  六探针等价），`platform-verification.yml` 的 PR 门禁步与 perf-budget 基线步改走 Rust，
  脚本删除；`benchmarks/measure-nfr-budgets.py` 部分迁移为 `whcode-xtask measure-nfr-budgets`
  （nfr201/202 迁 Rust，同夹具两版判定一致；nfr205/206 需 pywin32 控制台驱动，按 §5 登记
  局部缺口、脚本保留），CI 的 nfr201/202 步改走 Rust。`PYTHON_ALLOWLIST` 7→6、
  `python-inventory` 6/6、`toolchain-no-python` 无未登记执行、xtask 单测 136/136、clippy
  零告警、`coherence end --strict` exit 0（3 反例全 registered）。证据
  `artifacts/pr-bench-gate-migration-2026-12-06.md`、
  `artifacts/measure-nfr-budgets-migration-2026-12-06.md`。
- **G5 未取得**：G1—G4 的功能面与证据；其余 6 个 Python 脚本（nfr205/206 局部缺口与三个
  构建侧缺口＋web-ui-check／gui-probe 登记缺口）未迁、CI 实跑结论待推送回填（ADR-037）；
  因此第 7 节各项均不能成立。
- **G5 打包器迁移（2026-12-07）**：`package-windows.py` 迁为
  `whcode-xtask package-windows`（白名单打包、确定性 zip、仓库外安装验证与记录），
  `build-release.yml` 切换后删除脚本；`PYTHON_ALLOWLIST` 6→5，`toolchain-no-python`
  登记 2→1。同 `SOURCE_DATE_EPOCH` 两次打包字节一致；真实安装验证三条命令退出 0，
  `check-release --write` 四方一致。剩余 5 个脚本仍按 `rust-toolchain-policy.md` 登记。
- **并行说明**：执行期间另一会话在同一工作树有未提交改动（Goal、未读游标、设置等），
  本组未触碰其文件；复核基线取已提交的 `4588f8d`，其改动合入后需增量复核。

## 9. 追加任务（2026-12-03 用户指令，仅登记，暂不执行）

**状态：未执行**。本节只登记两项新任务与实施前置；用户指令“以上仅修订到任务书暂
不执行”，故未动源码、未新增 ADR、未改主账本任务号。实施需用户批准并逐项确认（见
第 9.4 节），预计新开 ADR-111 起。

### 9.1 任务 A：Rust 项目结构与工程管理全面优化

- **方向**：对本项目涉及的 Rust 项目结构与工程管理做全面优化，使其符合开源规范、
  行业规范、软件工程理论、国家标准与最新实践；重点加强**缓存管理**、**构建管理**
  （含依赖管理与编译产物管理）与**垃圾清理机制**；明确各环节的优化目标、适用范围
  与验收标准。对既往全部相关内容重审，不计成本代价，力求完美。
- **范围（待确认）**：
  1. 结构面：workspace 成员与 crate 边界、模块划分、单文件与单 crate 规模、依赖方向
     与 `test_layering` 白名单负担、公开 API 与 SemVer 稳定性；
  2. 依赖管理：依赖版本锁定与统一、重复依赖收敛、特性（feature）统一、传递依赖
     审计（许可、供应链、安全公告）、`Cargo.lock` 策略与可复现构建；**SPDX 3.0.1**
     （2026-12-03 用户指令采用最新正式版；3.1 仍为 RC1 预发布）：许可证表达式、
     依赖许可清单与 SPDX 3.0.1 SBOM 的生成／校验归本面，验收须给出文档产物与
     可重复命令；
  3. 构建管理：`[profile]` 设置、增量编译策略、`target/` 目录与键、CI 缓存键与命中、
     编译产物体积与符号策略、交叉编译与载荷分发；
  4. 缓存管理：构建缓存、下载缓存、运行期缓存（DuckDB 缓冲管理器、UI 缓存）与
     上限、缓存失效与清理策略；
  5. 垃圾清理：清理对象与触发阈值、清理工具（`whcode-xtask cache report|prune`、
     `clean`）、0 字节对象处理、清理证据落盘。
- **优化目标（待确认）**：逐环节给出可测量目标（体积、时间、命中率、上限、回归
  阈值），并注明测量方法与夹具。
- **验收（待确认）**：每环节“目标—适用范围—验收标准”三清单；改动脚本化门禁；证据
  落 `artifacts/`；不得降低既有安全、资源、平台与对等约束。
- **依据（待研读落盘）**：ISO/IEC 25010、ISO/IEC/IEEE 14764、GB/T 25000.51 系列、
  Rust API Guidelines、Cargo Book、**SPDX 3.0.1**（2026-12-03 用户指令；登记于
  `docs/guides/standards-baseline.md`）、OpenSSF 供应链实践（SBOM、SLSA、依赖审计）、
  本项目 ADR-018/036/106/107/109、`docs/guides/module-design.md`、`rust-toolchain-policy.md`。
- **方法**：先启发式研读标准并落盘（宪法原则 X）→ 现状清单（含证据）→ 按 ADR-108
  四级分级 → 逐项实施与回退验证；重审不排斥重写，但每次重写须先行为契约与失败路径测试。
- **复审触发**：`Cargo.lock` 或 `Cargo.toml` 结构变更、CI 缓存策略变化、新增依赖、
  平台或 Rust 工具链版本变化、清理阈值调整。

### 9.2 任务 B：本地长期脚本与 CI 全面 Rust 化

- **方向**：除 CI 中几个必要的第三方工具外，本地长期脚本（见脚本登记表）与 CI
  应全面 Rust 化。
- **范围（待确认）**：`.github/scripts/` 长期脚本与全部 CI 中被执行的 Python；迁移
  目标一律 Rust（`whcode-dev`／`whcode-xtask`）；与 ADR-107 及
  `docs/guides/rust-toolchain-policy.md` 的 B1—B5 清单合并推进。
- **例外清单（待确认）**：CI 中保留的“必要第三方工具”须逐项登记（名称、为何必要、
  替代方案缺失理由、退出条件），候选如 CodeQL CLI、`actionlint`、DuckDB CLI、
  `gh`、`rustup`、llvm-mingw 工具链；`requirements-dev.txt`（Pillow／fonttools／
  pywin32）随 GUI 探针与测量脚本迁移后删除。
- **验收（待确认）**：`python-inventory` 台账一致且新增脚本即失败；`rg` 被执行
  Python 路径清零（仅留登记例外）；防复活契约（含植入样本失败路径）通过；旧／新
  输出与退出码对照逐脚本取证；文档命令为 Rust 子命令。
- **关联**：与 G5-02（T457 迁移余项）同域，实施时合并批次，避免双重迁移。

### 9.3 与既有 G5 要求的关系

- G5-06（源代码与注释 `zcode` 字样清零）仍为未执行登记项；任务 A／B 实施时一并
  纳入批次，不重复立项。
- 任务 A 的重审结论应覆盖 ADR-109／T458 构建缓存与清理、AGENTS §7.2、`cache report|prune`
  等既往内容，发现偏差即以修正迁移处理。

### 9.4 实施前置（用户指令）

- 实施前遇到任何不明确或有多种选择的问题，逐个向用户提问确认（`docs/guides/knowing-before-doing.md`，
  宪法原则 X；AGENTS §10）；方向确认后先完成标准研读落盘再开工。
- 本节为纯登记，不进入执行队列；用户下达执行指令后，先补任务认知卡与逐项确认，
  再按 ADR 编号、任务号与 Check 编号正常立户。
