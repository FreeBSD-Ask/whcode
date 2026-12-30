# 发布检查表（G5；当前开发线 v0.1.2，最新正式版 v0.1.1，历史 v0.1.0 保留于标签 `v0.1.0`）

本文件是 G5（发布）的**可判定检查表**：每个条目给出判据、命令与期望证据。发布前逐项
执行并留证；任一条不满足即停止发布（不得以“已知问题”跳过，只能先修、先登记或按
ADR 修改判据）。

**适用版本**：`0.1.2`（工作区开发线；最新正式版为 `0.1.1`，2026-11-22；此前正式标签为 `v0.1.0`，
预发布 `v0.1.0-m0`—`v0.1.0-m0.8`）。
**发布动作**：推送 `v0.1.2-pre.1`（或正式 `v0.1.2`）标签触发 `.github/workflows/build-release.yml`；
含 `-` 的预发布标签由工作流自动以 GitHub `--prerelease` 创建 Release（ADR-047）。
**证据状态**：工作区版本以 `Cargo.toml` `[workspace.package] version` 为准；预发布 `v0.1.2-pre.1`
的 CI 运行号、发布包 SHA256 与六件资产清单在实跑后回填 §6.2；最新正式版仍为 v0.1.1（GitHub Release v0.1.1，2026-11-22）。
CI 证据以 GitHub Actions 最新 run 为准（ADR-037）。

## 1. 版本与账本一致

| 判据 | 命令 | 期望 |
|---|---|---|
| 工作区版本与 `Cargo.toml` 一致 | `cargo metadata --no-deps --format-version 1` | `whcode-bin`／`whcode-dev` 等包版本等于 `Cargo.toml` `[workspace.package] version`（当前 `0.1.2`） |
| CHANGELOG 有对应发布或预发布节 | `grep -n "^## \[0.1.2-pre.1\]" CHANGELOG.md`（正式版查 `^## \[0.1.2\]`） | 命中 `## [0.1.2-pre.1] — 2026-12-30`；正式发布时 `## [Unreleased]` 仅保留其后新增项 |
| README 版本行一致（中英两套） | `grep -l "0.1.1" README*.md \| wc -l` 与 `grep -l "v0.1.2-pre.1" README*.md \| wc -l` | 各 2（最新正式版＋当前预发布线，2026-11-17 用户指令收敛为中英） |
| 三方追溯与计数 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- counts`、`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- traceability` | `counts consistent`、`追溯一致：无断链` |
| 任务无未勾项 | `grep -c "^- \[ \]" specs/001-whcode-harness/tasks.md` | `0`（001 冻结后未勾项均带“迁移至 004-ZA-nnn”注记，见 ZA-004） |

## 2. 验收目标与平台证据

| 判据 | 命令／入口 | 期望 |
|---|---|---|
| 唯一验收目标（Windows 11 amd64，`x86_64-pc-windows-gnullvm`） | `platform-verification.yml` 的 `platform-windows` job | success（ADR-073） |
| FreeBSD 硬门禁 | 同工作流 `platform-freebsd` job | success（ADR-013 修订） |
| ARM64 构建交付 | `build-release.yml` 的 `release/arm64` lane | success（不入验收，ADR-043／074） |
| FreeBSD 构建交付（发布包，ADR-083） | `build-release.yml` 的 `package-freebsd` job（tag／手动触发） | success（不入验收）；实跑证据见 Check 464（2026-11-17 tag；2026-12-28 dispatch 复验 run `52279685606`） |
| 平台证据 | `platform-verification.yml` 全 job（`platform` 五平台矩阵、`contract-tests`、`measurements`、`supply-chain`、`docs-gates`）与 `platform-verification-scheduled.yml` 的 NetBSD 专项 | success 或按登记 skipped（NetBSD 仅证据） |

**已知间歇项**：A2（FreeBSD `whcode-bin` 测试二进制退出路径 SIGSEGV）仍 open（monitoring）；
红时按 `docs/guides/long-line-plan.md` A2 行判读并重跑，不得改写门禁语义。

**证据节奏（ADR-082，2026-11-16；2026-12-28 随 SA-010 拆为双工作流）**：矩阵只随**代码推送**产生证据；
纯文档推送跑 `docs-gates` 十项门禁；`extreme_scale`（1M 事件）与 NetBSD 由
`platform-verification-scheduled.yml` 的每周 schedule／手动 dispatch 专项覆盖（性能预算与桌面型测试
由同一工作流的手动 dispatch 输入触发）。核对发布提交时必须确认该提交含代码改动并引用其 run 号；
**被取消的运行不是绿**，不得作为证据。

## 3. 交付物与安装验证

| 判据 | 命令／入口 | 期望 |
|---|---|---|
| 发布包与 SHA256 对齐 | `build-release.yml` 内 `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- check-release --tag v0.1.2-pre.1 --arch amd64 --record …`（原 `check-release.py`，T457 迁移；`tag_version_matches` 接受 `v<版本>-<后缀>` 前缀） | 退出 0（包名／tag／sha256／记录四方一致） |
| 安装验证（仓库外解包运行） | 同工作流 `whcode-xtask package-windows --verify` | 三条命令有可归因信号、库文件生成 |
| 本机记录（amd64 gnullvm） | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- package-windows --target x86_64-pc-windows-gnullvm --verify --record artifacts/install-verify-windows-amd64.txt` | 记录含 `target_triple = x86_64-pc-windows-gnullvm`（第 4 行；前 3 行是标题、utc、package），且三条命令各有可归因信号 |
| 可重现构建 | `WHCODE_BUILD_STAMP` 由 CI 从提交时间导出（ADR-047） | 同一提交全新构建字节一致 |

## 4. 安全与告警

| 判据 | 命令 | 期望 |
|---|---|---|
| Code Scanning 零 open | `whcode-xtask code-scanning` | `0 条 open 告警` |
| 凭据不入库 | `git grep -nE "sk-[A-Za-z0-9]{16,}" -- . ':!local'` | 无命中 |
| 依赖与 action 版本 | `whcode-xtask check-actions` | 通过（最新版本＋固定 SHA） |
| 测试进程资源 | `whcode-xtask measure-resources --test <目标>`（`--features bench-measure`） | M1/C4 达标 |

## 5. 预算与性能

| 判据 | 入口 | 期望 |
|---|---|---|
| 冻结预算实测 | `perf-budget`（workflow_dispatch、`perf=true`） | 绝对预算步在参考机口径达标（托管 runner 差异按 ADR-025 登记） |
| 压力通道（记录型） | 同 job `whcode-xtask measure-memory-pressure` | 输出 `RECORDED`；无 `PASS/FAIL` |
| 稳定性 | NFR-204 24 h 深检结论 `artifacts/nfr204-verdict-24h-2026-11-02.md` | `verdict=通过` |

## 6. 发布说明必须列出的已知限制

1. **V-004 外部 SSH 节点未取证**：M7 服务端与回环、real-sshd 互操作 GO；跨机节点仍延后
   （ADR-013／ADR-016 条件）。
2. **真实 LLM 供应商**：客户端已接四端（T162—T167），真实协议工具调用链路按 ADR-088 收口
   （T384—T389／Check 478—479）；**Anthropic／Gemini 无真实凭据与端点，仅单元级取证**
   （ADR-088 修订，2026-11-21）。字段测试记录见 `artifacts/fieldtest-2026-11-17.md` 及
   `fieldtest2-2026-11-19.md`／`fieldtest3-2026-11-19.md`。
3. **5.5 小时 CI 长跑未取得合格数据**：NFR-204 以 24 h 本机深检收口（ADR-025 修订）；
   `long-run.yml` 窗口对 0.5 MB/h 无分辨力，结论口径不得改写。
4. **A2**：FreeBSD 测试二进制退出路径间歇 SIGSEGV（monitoring）。
5. **FTS 未启用**：按 ADR-076 触发条件（消息表 >100 万行且检索 p95 >200 ms）再评估。
6. **平台范围**：Windows 11 amd64 为唯一验收目标；FreeBSD 为硬门禁证据通道；其他 BSD
   仅作 SSH 远程开发目标（ADR-013 修订）。
7. **桌面型测试在托管 runner 上主题循环判红（开放观察）**：weekly schedule 的 `desktop`
   job（run `43855538365`，`c9a618c`）`whcode-xtask gui-probe` 的 `theme_cycle.ok` 对四套主题均为
   false（`actual_themes` 出现 `null`、后两帧像素全零，截图疑似抓到重绘前空帧），重跑同
   现象。交互式主题切换的人工证据仍按 V-003 口径认定，托管 runner 的非交互会话截图时序
   为待归因候因；ADR-027 复审触发已命中，未改写预算或判据（ADR-082 不改变其周期）。

### 6.0 四项限制的处置状态（v0.1.1，2026-11-22 用户“解决 3 的限制”）

上述 §6 七条已知限制中，四条被点名要求处理。逐项核查结论如下——**四项均为外部条件，
本机不可解；“解决”在此语境的诚实含义是把前置、承担者与退出条件写清，不伪造通过**
（宪法原则“不伪造”“山洞”）：

| 限制 | 本机核查事实 | 能否本机解决 | 退出条件与承担者 |
|---|---|---|---|
| V-004 外部 SSH 节点 | M7 服务端与回环已 GO（run 41481740766）；跨机节点需真实外部 BSD 主机，本机无可连节点 | 否——需外部节点 | 用户在 ADR-013 口径下提供至少一台外部 BSD 节点并执行 `ssh-acceptance`，证据落 artifacts；承担者＝用户／平台负责人 |
| Anthropic/Gemini 真凭据 | `local/sensenova.env` 仅 SenseNova；无该两家 API key 与端点；ADR-088 修订已把 tools 参数转换做单元级取证 | 否——需凭据与端点 | 用户提供凭据后，按 ADR-088 复审触发 2 重跑单元取证并做真模型 e2e；承担者＝用户／LLM 接入者 |
| A2 FreeBSD 退出路径 SIGSEGV | run 41290577560/41529766439 首现并复现，取证管线（truss-parallel／单线程复跑／VM 标记）已接线；间歇性、并行压力下退出路径崩溃 | 否——需 FreeBSD runner 复现 | 下一次 FreeBSD CI 复现时取 `truss-parallel.log` 定位 atexit／库析构顺序并修复；承担者＝平台负责人；未修复前按 monitoring 判读红，不改写门禁 |
| 桌面主题循环判红（托管 runner） | weekly desktop job run 43855538365 `theme_cycle.ok` 四主题 false（空帧截图）；本机无截屏与按键注入权限（资源专用模式同款限制） | 否——需 runner 交互桌面 | 在有交互桌面的 runner 上重跑 `whcode-xtask gui-probe` 完整模式，按 V-003 人工证据口径认定；承担者＝CI／GUI 负责人；ADR-027 复审触发已命中但未改写预算 |

四项均不构成 v0.1.1 发布的本地阻断（本机门禁全绿、账本全勾），但必须在发布说明中如实列出，
不得表述为已解决。

## 6.1 本版发布记录（v0.1.1，2026-11-22，已发布）

| 项 | 事实 |
|---|---|
| 版本 | `Cargo.toml` 工作区版本 0.1.1；README 中英两套版本行一致 |
| 账本 | FR 179／任务 410／Check 488 全勾；`counts consistent`、追溯无断链 |
| 本版范围 | 四端对等全量对齐（ADR-089/091/092）、真实协议工具调用（ADR-088 及修订）、
  GUI 线程预算收敛（ADR-093，空闲 28→22 满足 FR-712）、CUI 写类授权（ADR-090）等，
  详见 CHANGELOG `## [0.1.1]` 节 |
| 本地门禁 | fmt、clippy（`-D warnings`）、workspace 全量测试、layering/layout、
  counts/traceability/knowing-first/adr-limits/docs-style/eol/i18n/frontend-budget、
  coherence pre(反例 0)/mid(0) 全绿；GUI 线程 22≤24、吞吐 4194.0/s≥2000（单机样本，R-12） |
| 标签 | `v0.1.1`（annotated → 提交 `a313a88`，2026-11-22 19:34+08:00 推送） |
| 验收链证据 | `platform-verification` run `45022965966`（main push，12:34:15Z）：**run 级
  `cancelled`（被后续文档 push 的并发组取消），但 7 个实际执行的 job 全部 success**——
  `platform-windows`（唯一验收目标，12:56:04Z）、`platform-freebsd`（硬门禁，13:18:11Z）、
  `platform-windows-arm64`、`platform-openbsd`、`platform-dragonfly`、`measurements`、
  `triage`；其余 7 job 按登记 skipped。按 ADR-037 以 job 级结论为准，run 级 cancelled
  如实标注、不冒充“run 全绿”；被取消的 job 为 skipped，不影响已完成的硬门禁证据 |
| 发布构建 | `build-release` run `45022997717`（v0.1.1 tag，12:34:37Z）：**success**——
  `package-amd64-release`／`package-arm64-release`／`package-amd64-debug`／
  `package-freebsd-amd64-release`／`release` 五 job 全绿。六件产物齐备：
  `whcode-0.1.1-windows-amd64.zip`（33,690,627 B＋sha256）、
  `whcode-0.1.1-windows-arm64.zip`（31,718,716 B＋sha256）、
  `whcode-0.1.1-freebsd-amd64.tar.gz`（39,461,203 B＋sha256，ADR-083） |
| 文档分流 | `platform-verification` run `45023643811`（4aef0d3 文档 push）：`triage`＋
  `docs-gates` success，其余 skipped（ADR-082 分流口径成立） |
| Code Scanning | 0 条 open（2026-11-21 复核）；CI 每周复核保持 |
| 安装验证（CI） | `build-release` 的 `package-amd64-release` job 内含
  `whcode-xtask package-windows --target … --verify --record`，job success ⇒ CI 侧验证通过；
  记录在 runner artifact `install-verify-windows-amd64.txt` |
| 本机安装验证 | `artifacts/install-verify-windows-amd64.txt`（2026-11-22T13:29:18Z，
  gnullvm，三条命令退出 0、临时工作区库文件 798720 字节实际生成）。**口径说明**：
  `whcode-xtask package-windows --verify` 会先由本机重新打包（`build_package`）再验证，故记录中的
  zip 为 34,720,301 B／sha256 `8500d1ba…`；CI Release 产物为 33,690,627 B／sha256 见
  `whcode-0.1.1-windows-amd64.zip.sha256`，两者不是同一字节流。本机记录证明**本机构建路径
  可安装**，CI 产物的安装验证以 CI job 为准，不混用两份证据 |
| 本机安装验证（打包器迁 Rust 后） | 同文件 2026-12-07T13:41:43Z 记录：`whcode-xtask
  package-windows --target x86_64-pc-windows-gnullvm --verify --record …`，包 33,313,135 B／
  sha256 `ab8e1083…`，三条命令退出 0，与 `check-release --write` 四方一致 |

v0.1.0 的发布记录为历史事实，移至 §6.3，不改写。

## 6.2 预发布记录（v0.1.2-pre.1，2026-12-30，预发布）

| 项 | 事实 |
|---|---|
| 版本 | `Cargo.toml` `[workspace.package] version = "0.1.2"`；预发布标签 `v0.1.2-pre.1`（SemVer 预发布语法；按 `build-release.yml` 约定 tag 含 `-` 自动以 `--prerelease` 创建 Release）；最新正式版仍为 `v0.1.1` |
| 账本 | FR 232／任务 485／Check 557；Check 556／557 已按 `[exercised]` 回填；`counts`、`traceability`、`knowing-first`、`adr-limits`、`standards-baseline`、`docs-style`、`eol`、`arch-check`、`coherence pre`（反例 0）全绿 |
| 本版范围 | 全仓审计去 hack、缓存／构建／垃圾清理统一治理（FR-853／ADR-147）、测试临时资源 RAII 与结构治理（FR-854／ADR-147）、ADR-109 与 ADR-118 修订，详见 CHANGELOG `## [0.1.2-pre.1]` |
| 本地门禁 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo build --locked --workspace`、`cargo test --locked --workspace -- --skip extreme_scale`（rc=0，`FAILURE SUMMARY: 0`）、`cargo deny check` 四项 ok、`cargo audit --deny yanked` 漏洞 0／yanked 0；`whcode-tui/src/lib.rs` 3849 行（≤6000）；`file_index` perf 5 轮中位数 serial=7ms／bounded=2ms |
| 验收链证据 | `platform-verification` run `52741969189`（`workflow_dispatch`，commit `8abff24f`，2026-12-30T11:37:35Z→12:15:09Z）：**run 级 success**，`contract-tests`／`supply-chain`／`measurements`／`platform-windows`／`platform-windows-arm64`／`platform-freebsd`／`platform-openbsd`／`platform-dragonfly` 全部 success（`triage`／`docs-gates` 依事件条件 skipped）。说明：同提交 push 运行因旧提交 `08860c0c` 的 FreeBSD VM 作业占用并发组而 pending，改以独立并发组的 `workflow_dispatch` 对同一 commit 取得完整矩阵证据，按 ADR-037 以 Actions 日志与 artifact 为准 |
| CodeQL／Code Scanning | `codeql` run `52741672083`（push，commit `8abff24f`，11:35:42Z→12:14:04Z）：success（analyze-rust／javascript／actions）；Code Scanning open 告警 0（2026-12-30 复核） |
| 本机安装验证 | `artifacts/install-verify-windows-amd64.txt`（2026-12-30T11:24:12Z）：`whcode-0.1.2-windows-amd64.zip` 34,896,819 B，sha256 `812320c65c9de2052e74e6907414fa289a3bf98258663050634775ccd5ebba1b`；`--version`／`doctor --json`／`db stats --json` 三条命令退出 0，临时工作区库文件 798,720 B |
| 本机安全范围清理 | `clean --scope temp/toolchain/download/script --apply --record`：TEMP `whcode-*` 1947→12；旧版 llvm-mingw `20261104` 共 3 项 1.70 GB 回收（当前 `20261215` 保留）；`local/` 4189.9→2402.1 MiB；失败 0、阻塞 0；记录在本机 `artifacts/clean-run-20261230-*.json`（按 2026-12-08 决定不入库） |
| 预发布标签与发布构建 | 标签 `v0.1.2-pre.1`（annotated → 提交 `35670f33`，2026-12-30T12:19:30Z 推送）；`build-release` run `52748566276`（tag push，12:19:30Z→12:48:32Z）：**run 级 success**——`package-amd64-debug`、`package-amd64-release`、`package-arm64-release`、`package-freebsd-amd64-release`、`release` 五 job 全 success。GitHub Release `v0.1.2-pre.1`（`isPrerelease=true`，2026-12-30T12:48:14Z，https://github.com/FreeBSD-Ask/whcode/releases/tag/v0.1.2-pre.1）六件资产：`whcode-0.1.2-windows-amd64.zip` 34,892,304 B／sha256 `eb649a0ae3f4e7928ca1c9e1e4608bd454f9198bb71bd6e3f4e3f288da792ccd`、`whcode-0.1.2-windows-arm64.zip` 32,787,319 B／sha256 `8a78326a744126244d274409d2cc40a0c3e222c165ad40931aa77ec00d37af99`、`whcode-0.1.2-freebsd-amd64.tar.gz` 40,720,195 B／sha256 `9c3d6c03f46c6af21099572eed72dded4141ba83c50e1811a18793ee4d822eda`，及三份 `.sha256` sidecar（97／97／100 B，内容与资产摘要逐字一致）；`check-release` 三方交叉校验通过 |
| 已知遗留 | SonarCloud 新代码质量门为存量前端 JS/HTML 与 `web_cdp_common.rs` 问题（非本批文件）；SA-013 四条目（到期 2027-06-30）；`lru 0.16.4` informational（未启用可选链）；`check_release` 测试残留 12 个新鲜 TEMP 夹具；`--record` 同秒文件名覆盖限制 |

## 6.3 历史发布记录（v0.1.0，2026-11-17）

| 项 | 事实 |
|---|---|
| 标签 | `v0.1.0`（annotated）→ 提交 `712227c`，2026-11-17 推送 |
| 验收链证据 | run `43902805603`（代码提交 `14c2f3b`）：windows 16.6／arm64 14.8／freebsd 25.6／openbsd 1.4／dragonfly 2.3／measurements 27.8 分钟，全部 success |
| 文档提交 | run `43908904591`／`43910634901`／`43911318731`：triage＋docs-gates 0.3—0.5 分钟（ADR-082 分流） |
| 发布构建 | run `43911920856`：package-amd64-release 11.1／package-arm64-release 8.1／package-amd64-debug 5.9／release 0.6 分钟，全部 success |
| 产物 | `whcode-0.1.0-windows-amd64.zip` 33,364,477 字节＋`.sha256`；`whcode-0.1.0-windows-arm64.zip` 31,388,490 字节＋`.sha256` |
| Code Scanning | 0 条 open 告警（2026-11-17 复核；ADR-037／§5.2） |
| 本机安装验证 | `artifacts/install-verify-windows-amd64.txt`（2026-11-16T16:40:24Z，gnullvm，doctor `--json` 退出 0） |

下一版本起 Release 资产为六件：两平台 zip 各带 `.sha256`＋`whcode-<v>-freebsd-amd64.tar.gz` 带 `.tar.gz.sha256`（ADR-083），release job 数量断言同步收紧；v0.1.0 的两件产物为历史事实，不改写。

## 7. 发布后监控

- `platform-verification.yml` 随 `main` 运行（含 FreeBSD 硬门禁）；
- `code-scanning` job 每周 schedule 复核零告警（ADR-037／§5.2）；
- `perf-budget` 与 `desktop` 按需人工触发；
- `action-audit` 每周联网复核 action 版本（§5.1）。

## 8. 失效条件与复审

- 版本号递增后本检查表须随新版本重写（不沿用旧证据）；
- 验收目标、硬门禁或预算口径变更（ADR 修订）后，本表判据同步修改；
- 发布流程本身（build-release.yml 结构）变更后，`whcode-xtask check-release`（原 `check-release.py`）与本节须同批复核。
