# ZCode 4.2.0 对齐操作指南

- **日期**：2026-12-22（更新于 D-004-01 批准） | **依据**：ADR-105、ADR-106、ADR-107、ADR-108、ADR-123 | **强制级**：
  所有 ZCode 4.2.0 对齐批次必须按本指南登记与验收
- **基线**：ZCode `4.2.0`，commit `82a618d43999f50b22115cfba5d602ec2c6b9e8b`
  （2026-12-07；该 commit 无 tag，基线以 commit 固定；`local/zcode-src`）；研究清单见
  `research/zcode4-comparison/`
- **旧基线**：`v4.0.0`，commit `a4b4445141eb7d3b3e99eada9292775383bfc44e`（2026-11-23）；
  4.0.0 结论作为历史证据保留
- **性质**：操作指南，不替代 ADR 与主账本；冲突时以 ADR、`spec.md`、`tasks.md`、
  `checklist.md` 为准

## 1. 对齐判据

一个面登记为“已对齐”，必须同时满足：

1. **行为**：状态机、错误语义、权限检查、幂等与可审计性与 ZCode 4.2.0 行为规格一致；
2. **UI**：布局结构、交互状态、键盘可达、空态与错误态一致；视觉 token 来自
   `whcode_domain::theme_tokens`，不复制目标资产；
3. **四端**：`whcode-app::surface::SURFACES` 的状态与真实锚点一致；不提供的端有理由码；
4. **证据**：正向与失败路径测试、预算审计、`traceability`／`check_counts`／`coherence`
   通过；CI run 或 artifact 可定位；
5. **差距**：矩阵无未登记差距；有意差异有理由、代价、承担者与复审触发；
6. **重判**：4.0 已对齐面若被 4.2 增量触及，必须按 4.2 证据重新判定并补目标 FR／任务／Check，
   不得沿用旧结论；矩阵 `已对齐` 相应降为 `部分`。

只满足行为或只满足 UI，登记为“部分”。

## 2. 五态与处置

| 状态 | 含义 | 处置要求 |
|---|---|---|
| 已对齐 | 行为与 UI 都有锚点，证据齐全 | 保持，纳入回归 |
| 部分 | 有后端或单端，缺另一维 | 必须写缺什么、目标 FR、预计批次 |
| 缺 | 无可运行锚点 | 必须有目标 FR；不得只写“后续” |
| 有意差异 | 与 WHCode 铁律冲突且已批准 | 写理由、代价、承担者、复审触发；不得写成已对齐 |
| 不提供 | 经批准删除或转底层支持（D-004-01，2026-12-22） | 必须写理由码（闭集：`native-gui-only`、`security-boundary`、`platform-scope`、`supply-chain`、`cloud-required`、`superseded`）、批准编号与复审触发；底层能力保留时注明入口 |

“登记不排期”是“缺”的子类，必须写明不排期理由（平台范围、安全、资源、供应链）。

## 3. 矩阵格式

面级矩阵在 FR-809 落地后成为受校验产物，建议字段：

| 字段 | 要求 |
|---|---|
| `surface_id` | 稳定标识，优先复用 `SURFACES` 的 id；UI 专用面用 `ui.<域>.<面>` |
| `upstream_evidence` | 源码路径＋commit（或 `docs/**` 路径）；不得只写“ZCode 有” |
| `whcode_surface` | 命令面／视图面／前端锚点；没有写“无” |
| `state` | 已对齐／部分／缺／有意差异／不提供（删除／转底层支持写 `disposition`，不作状态） |
| `difference` | 有意差异的理由、代价、承担者；其他状态写缺口 |
| `fr_task_check` | 目标 FR、任务、Check；已对齐写既有锚点 |
| `review_trigger` | 绑定命令或上游变化条件 |

矩阵生成后由契约测试校验状态枚举、缺口 FR 与有意差异理由（不校验行序）；手工改动导致失败即按 FR-619—621 处理。

## 4. 净室复刻流程

1. **研究**：只读 ZCode 源码与文档，产出行为规格、状态机、布局结构、验收判据；
   证据写进 `research/zcode4-comparison/`，不把 TS／TSX 代码搬进 `crates/**`。
2. **规格**：把行为写成 FR 的判据（Given／When／Then）与 Check 的可判定条件；UI 写结构
   与状态，不写“像 ZCode 一样好看”。
3. **实现**：只读规格与 WHCode 契约；原生 GUI 用 iced，Web 用服务端直出＋原生 ESM；
   不引入 Electron／WebView／Tauri（ADR-026）。
4. **比对**：结构断言、行为测试、预算审计、键盘与空态检查；差异回到规格，不靠目视。
5. **收敛**：每批只关闭已登记差距；未达标不勾 Check；新差距登记后再排期。

## 5. 批次与试点

| 批次 | 范围 | FR |
|---|---|---|
| P0 | 对齐基线与矩阵、V4 投影、Web 布局试点 | FR-809—811 |
| P1 | GUI／TUI 布局收口、侧栏、分屏、命令面板、设置 | FR-812—816 |
| P2 | 预览、计划与 Goal、动态工作流、技能／插件、自动化 | FR-817—821 |
| P3 | 远程／分享、供应商、多模态、反馈与更新 | FR-822—825 |
| 横向 | 并发优先、复核重写、Rust-only 工具链 | FR-826—828 |
| P4 | 4.2.0 增量面 | FR-830—FR-849 |

P4 已由 `specs/004-zcode420-full-alignment/`（ZA-001—ZA-040）承接并推进（ZA-001—ZA-014 已收口）；任务书条目 TB-15—TB-20 只作历史与证据引用。

试点判据（FR-811／T440／Check 512）：Web 对话页的会话态消息区与 composer 位于同一滚动
视口；composer 在该视口内 sticky 到底；底部 16px 留白在视口之外；主列宽度按 864／1280
断点切换；无 JS 历史仍可读；Web 预算不破；SSR 结构测试与 CSS 断言通过。GUI／TUI 不在
试点内，按 FR-812 登记为“部分”。

## 6. 有意差异登记（初始）

| 面 | 差异 | 理由 | 复审触发 |
|---|---|---|---|
| 桌面壳 | Electron＋React → iced 原生 | ADR-026 铁律；禁止浏览器套壳 | ADR-026 修订 |
| 前端构建 | Vite／打包器 → 服务端直出＋ESM | ADR-014；50 KB JS 预算 | 预算或前端架构修订 |
| 账户与云 | 登录／Coding Plan／云分享 → 可选、本地优先 | NFR-218；不强制账户与联网 | 用户批准云能力 |
| 运行期插件 | 市场＋运行期加载 → 静态分层、登记不排期 | 零 unsafe、分层与供应链约束 | 插件沙箱 ADR |
| 移动远控／Bot（含一键更新与事件推送） | Relay／Bot Channel／远端主机一键更新／离线事件推送 → 登记不排期 | 回环默认、配对、最小权限与推送凭据未立 ADR | 远程安全 ADR |
| 内嵌浏览器预览 | WebView → Rust 原生渲染栈（pdfrum／betteroffice／Servo） | ADR-026 保持；GUI 不嵌浏览器；ADR-138 已批准原生栈 | 依赖核验失败或上游预览协议变化 |
| 浏览器扩展 backend | Chrome／Edge 扩展驱动用户浏览器 → 不做设备浏览器 backend，本机 HTML 不内嵌预览 | 扩展 backend 与 WHCode 设备面无对应；ADR-026 禁内嵌浏览器；ADR-112 默认不含设备控制 | ADR-026 修订或设备浏览器 ADR 批准 |

## 7. 剩余任务的执行分组

G1—G5 已于 2026-12-07 收口。4.2.0 增量面由 P4 立项（FR-830—FR-849、T460—T479、
Check 532—551）；2026-12-22 起全量面级收口由 `specs/004-zcode420-full-alignment/`
（独立账本 ZA／ZC）承接，001 的上述条目已冻结为历史；任务书见
`specs/001-whcode-harness/source-whcode-taskbook-v6-zcode420-alignment.md`（TB-15—TB-20）。
主账本 `specs/001-whcode-harness/tasks.md` 与 `checklist.md` 保留历史记录，不再追加对齐进度。

## 8. 证据与门禁

- 每批最低门禁：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo test --locked --workspace -- --skip extreme_scale`、`whcode-xtask counts`、`traceability`、`coherence --phase pre`；
  涉及前端加 `whcode-xtask frontend-budget` 与 GUI 探针；涉及布局加 `whcode-xtask eol`、`docs-style`。
- CI 未运行：按 ADR-037 登记缺口；本地结果只作复现，不冒充通过。
- 证据落 `artifacts/`；矩阵与 Check 引用同一证据路径。

## 9. 复审触发

1. `git -C local/zcode-src log -1 --format=%H` 不等于 `82a618d4...` ⇒ 复审清单与矩阵。
2. `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability` 出现新 FR 缺任务／Check ⇒ 补账本后再实施。
3. `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- frontend-budget` 或 GUI 探针失败 ⇒ 复审布局与预算。
4. 矩阵出现未登记差距 ⇒ 该批不得勾 Check。
5. 任何“复制目标代码／资产”的证据 ⇒ 停止该批，按净室流程重做。