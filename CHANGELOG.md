# 变更记录

本文件记录可观察的变更。格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，
版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

**版本标记约定**：

- 已发布版本以去掉预发布标识的 Git 标签为准（`v0.1.0`，2026-11-17；`v0.1.1`，2026-11-22），
  对应 `[0.1.0]`（2026-11-16 正式发布）与 `[0.1.1]` 节；
- `v0.1.0-m0`—`v0.1.0-m0.8` 为 M0 期间的预发布快照标签，只标记“该里程碑证据齐备时的代码状态”，
  已被正式版本取代；
- 预发布标识只在强制验收全部通过后才去掉；预发布快照 `v0.1.2-pre.1`（2026-12-30）汇聚 0.1.1 之后
  至该日的累积变更，`[Unreleased]` 仅记录其后的新增项。

## [Unreleased]

（`v0.1.2-pre.1` 之后的新增变更在此累积。）

### 变更

- **ADR-149 后续收口：CI 峰值内存取证与严格 lint／供应链复核（2027-01-02）**：新增
  `whcode-xtask peak-memory`（`bench-measure` 特性，Rust／sysinfo 进程树 RSS 采样，7 个单测），
  由 `build-release.yml` 包裹 Windows amd64／ARM64 的 release 与 release-symbols 四条构建 lane
  并上传 JSON 证据；信号链纪律为 `measured=true` 且 `exit_code=0` 才算有效，零样本退出码 2、
  子进程失败透传原退出码，报告同时披露标称间隔与实测 `effective_interval_ms`。三轮取证：
  首轮 `53160327247`（全 6 job success）取得粗分辨率证据（有效间隔 709—1071 ms）；
  第二轮 `53165441317` 因 `remove_dead_processes = false` 残留陈旧进程条目致峰值虚高
  （32508—47087 MB／1065—1172 进程）而**判为作废**，根因与修复见 ADR-149 §11.5；
  第三轮 `53170814188`（5 个 Windows job success）取得有效证据：进程树峰值
  2149.5—3381.5 MB（2.10—3.30 GiB）、单进程峰值 973.7—3110.8 MB、有效间隔 174—246 ms，
  单进程峰值与首轮偏差 ≤ 7.5%，不触发 profile 回退。复核结论：全仓 44 处
  `#[allow]`／`#[expect]` 均带 `reason`、0 处豁免 ADR-149 新增 lint；`cargo deny check`
  四项 ok，构建脚本白名单的单平台未命中属三平台并集预期，保持原状；§8 第 10 条复审命令清单
  在本机全部通过（89 个测试目标、0 FAILED）。ADR-149 §11 与
  `artifacts/rust-toml-hardening-2027-01-01.txt` §8 已回填完整证据。
- **会话行悬浮详情 Web 侧 worktree 快照（z.M.134／FR-813，2027-01-01）**：会话 cwd 相对路径按
  工作区根拼接展示；worktree 会话悬停时按 cwd 经 `GET /api/workspace/status?path=` 单独查询只读
  Git 快照（每次悬停查询、不轮询、失败静默隐藏分支行）；新增应用层
  `whcode_app::workspace::resolve_workspace_subdir` 校验候选为工作区内已存在目录（越界／不存在／
  非目录一律 400）；测试 `resolve_workspace_subdir_accepts_inside_and_rejects_escape`／
  `workspace_status_path_stays_within_workspace_root`；矩阵 z.M.134 锚点更新（GUI 仍缺
  worktree cwd 独立查询与远程设备徽标）。
- **Rust TOML 配置加固与构建基线（2027-01-01，ADR-149；用户逐项确认后“全部批准建议”）**：
  - 安全加固：`.cargo/config.toml` 为 x86_64／aarch64 gnullvm 目标加 `-C control-flow-guard=yes`
    ＋`-C link-arg=-Wl,/guard:cf`＋`-C force-frame-pointers=yes`（CFG 只加编译选项时实测不生成
    函数表，链接参数为必需；debug 二进制验收函数表 10033 项）；`[env]` 为两个 gnullvm 目标设
    `CFLAGS_*`／`CXXFLAGS_*` 为 `-fstack-protector-strong`；`[registry] global-min-publish-age = "7 days"`、
    `[http] ssl-version = "tlsv1.2"`＋`check-revoke = true`、`[resolver] incompatible-rust-versions = "fallback"`；
  - release profile：`lto = "thin"`、`codegen-units = 1`、`overflow-checks = true`、`trim-paths = "object"`，
    显式写出 `opt-level = 3`、`incremental = false`、`rpath = false`、`debug-assertions = false`；
    新增 `[profile.release-symbols]`（`inherits = "release"`、`debug = 2`、`strip = "none"`），
    `build-release.yml` 增加 amd64／arm64 两条 `release-symbols` matrix 与符号 artifact 上传；
  - lint 基线：`[workspace.lints.rust]` 新增 `warnings`、unsafe 补充三项、`non_ascii_idents`、
    `keyword_idents_2024`、`unexpected_cfgs`、`let_underscore_drop`、`missing_docs`、`unreachable_pub`、
    `missing_debug_implementations` 为 `deny`；`[workspace.lints.clippy]` 将 `dbg_macro`、`todo`、
    `unimplemented`、`allow_attributes_without_reason` 升 `deny`，新增 `unwrap_used`、
    `undocumented_unsafe_blocks`、`multiple_unsafe_ops_per_block`；新增根 `clippy.toml`
    （`allow-unwrap-in-tests = true`，同步布局白名单与 `repository-layout.md`）；
    `[workspace.lints.rustdoc]` 显式 `deny` 十项（含 `missing_crate_level_docs`、`unescaped_backticks`）；
    `[workspace.lints.cargo]` 四项 `deny`（含 `unused_dependencies`）；`rustfmt.toml` 显式
    `style_edition = "2024"`；
  - 供应链：`deny.toml` 启用 `[bans.build]` 构建脚本白名单与可执行文件／解释型脚本／归档扫描
    （`multiple-versions = "warn"`；带 SHA-256 的 `libloading` 测试 DLL bypass 与上游测试脚本 glob
    bypass），`[licenses]` 设 `include-dev = true`、`unused-allowed-license = "deny"`、
    `unused-license-exception = "deny"`、`confidence-threshold = 0.95`，`[advisories]` 保持
    `unmaintained`／`unsound = "workspace"` 并新增 `unused-ignored-advisory = "deny"`、
    `ignore-expiry = "P90D"`、`patched = "deny"`，`[sources] required-git-spec = "rev"`；
    新建 `.cargo/audit.toml`；CI 的 cargo-deny 固定版本由 0.22.2 升至 0.22.3；
  - 治理与清理：新增 ADR-149，修订 ADR-069（`unused_dependencies` 升 `deny`）、ADR-109（profile
    策略）与 ADR-148（供应链治理字段）；同步 `docs/guides/build-cache-policy.md`；
    清理 `let_underscore_drop`、`unreachable_pub`、`missing_debug_implementations`（凭据／令牌／
    会话类类型采用脱敏手写 `Debug`，不暴露秘密字段）、`unwrap_used` 与 rustdoc 反引号命中；
    本地 `fmt`、`clippy -D warnings`、`cargo doc -D warnings`、`cargo test`（跳过 `extreme_scale`）、
    `cargo deny check`、`cargo audit --deny yanked` 与 `coherence pre` 等门禁已复跑；远端
    结论已由 `platform-verification` `53108286149`（success）与 `build-release` `53102976357`
    （success）回填至 ADR-149 §10（ADR-037），amd64／arm64 的 CFG 函数表分别为 7160／7113
    项，符号 artifact 双架构归档成功，amd64 主程序 30,486,528 字节（约 29.07 MiB）；
    补遗修订：适用标准对齐标准基线（SPDX 3.0.1）、§10 补登 docs-only 复核运行
    `53114966128` 并修正 build-release 轮次计数、§8 复审命令清单纳入全 feature 组合 clippy；
    补遗提交 `af23052f` 的全量路径复核 `platform-verification` `53126767551` success，
    此后文档级提交的 docs-only 复核不再逐条登记（以最新全量运行为锚点）。

- **设置页二级导航与搜索（z.M.088 GUI 侧，2027-01-01）**：GUI `panels_panel` 新增二级导航
  pills（全部＋15 分区）与设置搜索输入（`settings_nav`／`settings_section_visible`，按本地化
  区块标题大小写不敏感过滤并隐藏不匹配分区；`Message::SettingsSectionPick`／
  `SettingsFilterChanged` 只改本地界面状态，不触库）；新增 i18n 键 `gui.settings.all`／
  `gui.settings.search` ×16 套＋PO 同步；补齐此前 Web 文案缺失的 13 个 i18n 键
  （`web.chat.scroll_bottom`／`web.chat.side`／`settings.appearance.font_hint`／
  `settings.providers.empty`／`web.context.*`／`web.permission_mode.*` ×16 套＋PO 同步），
  重试与设置搜索占位文案复用既有 `web.task.retry`／`gui.settings.search`；矩阵
  z.M.088／z.M.065／z.M.130 锚点更新。
- **CI 宿主机升级至 Ubuntu 26.04（2027-01-01）**：四个工作流中的 `ubuntu-latest` 全部改为显式
  `ubuntu-26.04`（`platform-verification.yml` 的 `triage`／`docs-gates`／平台矩阵三台 VM 宿主／
  `supply-chain`，`platform-verification-scheduled.yml` 的 `netbsd`／`action-audit`／`code-scanning`，
  `build-release.yml` 的 `package-freebsd`，`a2-diagnosis.yml` 的 `freebsd-a2-diag`），
  避免 `-latest` 映射随 GitHub 默认镜像漂移；ADR-083 正文中的 `ubuntu-latest` 为当时决策的历史记录，
  保持原样。全部 19 个 job 的 `timeout-minutes` 核对无缺失（既有设置保持不变）；
  `whcode-xtask workflows` 门禁新增校验：每个 job 必须声明正整数 `timeout-minutes`，缺失或非正数即失败，并补 `missing_timeout_fails`／`non_positive_timeout_fails` 单元测试。
- **解除子代理个数限制（2026-12-31）**：按用户指令取消业务层固定上限（每 turn ≤2、累计 ≤16、
  在途 ≤2、并发天花板 8）；递归深度仍为 1，看门狗、取消、失败传播、单写者与全局有界
  执行器约束保留。`SubagentOrchestrator` 移除 `max_in_flight` 字段与 `MAX_IN_FLIGHT`／`MAX_TASKS`
  常量；`SubagentRuntime` 不再解析 `WHCODE_SUBAGENT_MAX_IN_FLIGHT`，`max_in_flight()` 返回 0
  表示无上限（GUI/TUI 徽标渲染为 “∞”）。

### 修复

- **Code Scanning 零告警收口：markdown.js 图片地址消毒重构（2027-01-01，AGENTS §5.2）**：
  CodeQL 报出 4 条 open 告警（`js/xss` high ×2 与
  `js/client-side-unvalidated-url-redirection` medium ×2，`markdown.js:491/500` 的
  `img.src`）。实际数据流已经 `safeImageUrl` 白名单（http(s)／严格 `data:image`
  Base64），但“正则校验后原样返回”不可被静态分析识别为净化。重构为 `new URL` 解析
  产物返回（解析失败即拒绝，协议白名单与 data 路径校验语义不变），让消毒对数据流
  分析可追踪；行为差异仅为 URL 规范化，图片加载语义不变。复检以推送后 CodeQL
  分析与 `whcode-xtask code-scanning` 为准（ADR-037）。
- **compact 缺失库与并发维护的报错竞态（2027-01-01）**：`compact_database` 原先先取
  维护互斥锁、后做存在性检查，并行测试持锁时“缺失库”场景以约三成概率返回
  `InvalidState` 而非 `NotFound`（`compact_rejects_missing_db_and_concurrent_maintenance`
  间歇失败）。把只读存在性检查移到锁前：缺失文件确定性地返回 `NotFound` 且不占用
  维护锁；检查通过后文件被外部删除仍由打开／复制路径以 IoError 拒绝，并发安全面
  不变。“并发维护”场景的测试同步改为真实存在的占位库文件，断言保持确定性。
- **ADR-149 远端 CI 加固修复（2027-01-01，`0c88c4e6`／`362ad8b7`／`9e057f89`）**：首轮至
  第三轮 Actions 暴露本地默认配置未覆盖的差异——引导构建的 `rust-lld` 不接受 clang 驱动
  参数 `-Wl,/guard:cf`（5 处引导步骤改用 `RUSTFLAGS` 仅保留编译期选项）；`warnings = deny`
  在 Linux／FreeBSD 下命中 `whcode-platform` 两处 Windows 专属项；xtask 在全 feature 组合
  下有 33 处 `let_underscore_drop` 与 4 处死代码；FreeBSD VM 缺 `git` 使参照基线测试失败。
  逐项修复后 `platform-verification` `53108286149` 与 `build-release` `53102976357` 全绿，
  证据见 ADR-149 §10。
- **供应链安全升级：zbus RUSTSEC-2026-0752（2027-01-01，ADR-148 §7）**：advisory 数据库收录
  2026-12-31 发布的 zbus 死锁漏洞（影响 5.19.2／6.11.0）；锁定 zbus 5.19.3 与 6.12.0
  （含 zbus_macros 5.19.3／6.12.0、zbus_utils 6.3.0），`cargo audit --deny yanked` 与
  `cargo deny check` 四项恢复通过（余 5 条 ADR-148 已登记 unmaintained informational warning）。
  因 7 天发布冷却期阻挡刚发布的修复版，更新时一次性使用
  `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow`；`.cargo/config.toml` 冷却窗口保持不变。
- **审计遗留收口（A31-19／A31-20，2026-12-31）**：
  - 临时工作区授权清单目录由 `TEMP/workspace-auth/` 改为 `TEMP/whcode-workspace-auth/`（`TEMP_AUTH_DIR` 常量），落入 `clean --scope temp` 的 `whcode-` 前缀扫描；`TEMP_PREFIXES` 追加旧版 `workspace-auth` 兼容前缀以回收历史残留；`for_connection_maps_memory_and_file_workspaces` 断言前缀，新增 `scan_temp_matches_legacy_and_prefixed_workspace_auth` 覆盖新旧目录与无关目录不误删；
  - A31-20 的 ACL 异常归因回填审计报告：凭据夹具直写系统 TEMP 触发 `file_secret_write` 递归收紧父目录 ACL，该夹具已于 `03946868` 改为独立子目录；`clean` 维持 blocked 分类不重试。
- **全仓逐模块审计、CI 红灯修复与缓存／构建／清理治理（2026-12-31）**：
  - 修复 CI 基线红灯：`ADR-148` 补“已知限制与失效条件”节（4 条复审触发绑定命令＋判定规则），解除 `coherence --phase pre` 的 2 条未登记反例（`COH-A8-02`／`COH-M1-04`）；
  - 按 `AGENTS.md` §5.1 同步 3 个 VM action 至上游最新版本＋固定 SHA（`freebsd-vm v1.6.2`、`netbsd-vm v1.5.5`、`openbsd-vm v1.5.0`），`check-actions` 离线／在线门禁通过；
  - 消除 SonarCloud 12 条 open 问题：`chat.js` 的 `t()` 补齐参数插值（同时修复 6 处 i18n 占位符未替换的实际缺陷），两处回溯正则改线性扫描，`chat.html` 补空态标题兜底文本与文件输入 `aria-label`，`web_cdp_common.rs` 异步截图落盘改 `spawn_blocking`；前端预算仍达标；
  - 缓存／构建／清理：`clean --record` 证据文件名加 scope＋pid 防同秒覆盖；`clean::dir_size` 改迭代栈且 `cache.rs` 复用同一实现；`setup-windows-llvm` 兼容同宿主同版本等价工具链并导出实际可用工具链名（本机 TUNA 镜像 404 场景）；`artifacts/whcode-deep-audit-2026-12-30.md` 删除尾部脚本残片；回填 `rust-toolchain.toml` 1.101.0 实测值；统一 `standards-baseline.md` 的 ISO/IEC 25051 版本与版本号；
  - 测试资源：`whcode-platform::testing` 与 `whcode_dev::testing` 新增线程局部清理簿与作用域守卫，`temp_dir_path`／`temp_file_path` 迁移约 149 处手写临时目录夹具，生产临时路径经编译核验保持不变；`whcode-store::test_util` 共享根改常驻 `OnceLock<TempDir>` 防跨线程误删；
  - 审计报告 `docs/analysis/audit-2026-12-31-comprehensive.md`；SA-013 的 Check 555 新落 `whcode-xtask reference-baseline` 参照工装（采集元数据、七组表面登记、上游 commit 绑定与重采判定），七组表面证据仍需真浏览器采集，相关 Check 保持 `missing` 不伪造勾选。

### 变更

- **markdown 渲染扩展块（z.M.087／FR-817，2026-12-31）**：
  - GUI `md_project`／Web `markdown.js`／TUI `markdown::project` 同规则新增：有序列表（`1.`／`1)`）、引用块（`>`）、GFM 表格（表头＋分隔行＋数据行，列数按表头补齐／截断）、`~~删除线~~`（未闭合 `~~` 与单波浪线保持字面）；表格单元格与引用块内仍走行内码与 http(s) 链接规则；
  - Web 表格输出 `table`／`thead`／`tbody`，引用块用 `blockquote`，删除线用 `<del>`，仍只用 `createElement`／`textContent`；GUI 删除线用 iced `Span::strikethrough`，TUI 用 `Modifier::CROSSED_OUT`；CSS 增表格／引用／删除线样式，前端预算仍达标；
  - Web 图片画廊（z.M.136，2026-12-31）：`markdownNodes` 将 ≥2 张相邻图片块合并为 `.proj-md--gallery`（flex，惰性加载），单张仍输出 `.proj-md--image`；CSS 新增画廊布局；矩阵 z.M.136 Web 锚点更新（GUI 画廊未落）。
  - GUI 消息重试（z.M.076，2026-12-31）：新增 `Message::ChatRetry`，从 `chat_history` 取最近一条用户消息文本重新提交（复用既有发送流程，失败无消息时显式反馈）；composer 行新增“重试”按钮（`on_press_maybe`，turn 运行中禁用）；矩阵 z.M.076 GUI 锚点更新（Web 重试已有，CUI/TUI 仍缺）。
  - Web 回到底部按钮（z.M.075，2026-12-31）：`chat.html` 新增 `#scroll-bottom`，`chat.js` 在远离底部时显示并点击滚动到底部；CSS `.scroll-bottom`；矩阵 z.M.075 Web 锚点更新（虚拟化行测高缓存与 `loadOlder` 仍缺）。
  - Web 表格工具条（z.M.087，2026-12-31）：`chat.js` 在投影渲染后幂等追加 `proj-md__table-toolbar`（复制为 Markdown／下载 CSV），`tableToMarkdown`／`tableToCsv` 生成；CSS 新增工具条样式；矩阵 z.M.087 Web 锚点更新（残余：GUI 应用内图片渲染、预览专用渲染器、图片画廊 z.M.136；mermaid 按 z.M.078／LIC-020）。
  - Web 选区副会话入口（z.M.128，2026-12-31）：`chat.html` 新增 `#chat-side` 辅助对话按钮；`chat.js` 经 `/api/sessions/fork`（at_seq = projection.base().seq）创建子会话并在新标签打开；矩阵 z.M.128 Web 锚点更新（TUI/GUI 仍缺）。
  - 审计遗留收口（A31-19／A31-20，2026-12-31）：`workspace_auth` 临时回退改为 `TEMP/whcode-workspace-auth`（`TEMP_AUTH_DIR`）并回收旧 `workspace-auth` 前缀；凭据夹具 ACL 异常归因回填（已于 `03946868` 修复）。
  - Web 行内图片与代码块高亮（z.M.087，2026-12-31）：`markdown.js` 新增 `safeImageUrl`／`splitImages`（http(s)/data:image，惰性加载）与 `highlightCodeLine`（rust/js/python/bash/sql/toml/c 关键字/字符串/注释/数字，无第三方依赖）；围栏语言标签驱动高亮；CSS 新增图片与高亮样式；矩阵 z.M.087 Web 锚点更新。
  - Web 设置页外观与导航（z.M.088／z.M.130，2026-12-31）：`settings.html` 新增 `#settings-nav` 二级导航 pills 与 `#settings-search` 过滤输入、`#s-appearance` 外观区块；`settings.js` 新增 `wireSettingsNav`／`wireAppearance`；新增 `appearance.js`（UI 字号 12—20 px 持久化与 `--text-*` 缩放）；`app.js`／`chat.js`／`settings.js` 启动时应用偏好；注册 `/appearance.js`；GUI 全局字号缩放收口（`panels.rs`／`side_pane.rs` 改 `scaled_size`）；矩阵 z.M.088／z.M.130 锚点更新。
  - Web 消息重试（z.M.076，2026-12-31）：`chat.html` 新增 `#chat-retry` 重试按钮；`chat.js` 取最近一条 `user_input` 投影行文本重新提交；矩阵 z.M.076 Web 锚点更新（CUI/TUI/GUI 仍缺）。

## [0.1.2-pre.1] — 2026-12-30（全仓审计去 hack 与缓存／构建／清理治理预发布）

### 修复

- **全仓审计去 hack、缓存构建清理治理与测试资源回收（FR-853／FR-854／ADR-147，2026-12-30）**：
  - `whcode-xtask clean`／`cache` 统一重构：修复经 `cargo run` 调用时误把父进程 `cargo.exe`
    判为活跃构建、导致 `--scope target --apply` 必然自锁的问题（改为只认 `rustc.exe`／
    `rustdoc.exe`／`cargo-clippy.exe`／`clippy-driver.exe`）；`target` 改子项级扫描并在
    Windows 上保护正在运行的可执行文件（计入受保护跳过，不复制自身、不启动动态路径进程）；
    新增 `--json`、`--cache-dir`、`--policy-file`、`--max-age-days`、`--ignore-active` 选项与
    `toolchain` scope（只回收非当前锁定版本的 llvm-mingw 目录与归档）；`cache report` 归因输出
    `target`／`debug`／`release`／`incremental`／DuckDB 缓存／工具链缓存体积并支持 `--json`；
    `cache prune --apply` 在 `target/` 内运行不再直接拒绝，改走受保护子项级清理；
  - 默认 llvm-mingw 缓存目录由系统 TEMP `whcode-toolcache` 改为仓库内 `local/toolcache`
    （`--cache-dir`＞`WHCODE_TOOLCACHE`＞默认；CI 显式导出 runner 临时目录不受影响，ADR-118 修订）；
  - `whcode-dev` 抽取共享库 `whcode_dev`（`util`／`build_info`／`duckdb_fetch`），`whcode-xtask`
    迁至标准布局 `src/bin/xtask/main.rs` 并移除 40 余条 `#[path = "xtask/..."]` 与 5 份重复
    `util.rs` 编译；新增 `whcode-xtask fetch-duckdb` 与 `build-info [--json]`（DuckDB／
    llvm-mingw／目标三元组／rustc `-Vv` 哈希等字段）；`[workspace.package]` 升 `0.1.2` 并补
    `repository` 元数据；`package_windows` 的 `read_version` 测试改动态包版本＋合成夹具，不再写死版本号；
  - `whcode-platform` 新增默认关闭的 `test-support` 特性与 `TempDir` RAII 守卫（Drop 自动回收、
    Windows 句柄释放退避重试、零新增外部依赖），替换 6 处无守卫临时目录夹具并消除
    `turn/subagent_tests.rs` 的 `Box::leak`；`file_index` 临时目录改用守卫；
  - `whcode-tui` 内联单元测试拆至同目录 `src/tests.rs`，`lib.rs` 由 6390 行回到 3849 行（≤6000
    行上限）并删除 `architecture.toml` 的 `max_file_lines = 6500` 覆盖；`file_index` perf 测试改
    预热后 5 轮交替中位数测量并收紧上界至 6 倍＋400 ms；
  - CI 缓存键按 ADR-109 §2.3 补齐 `runner.os`、目标通道、安装锁定工具链后的 `rustc -Vv` 哈希与
    `Cargo.lock`／`rust-toolchain.toml`／`.cargo/config.toml` 哈希维度（仍不缓存 `target/`，
    ADR-082 §5）；DuckDB 缓存键改由顶层 `env.DUCKDB_VERSION` 驱动并由契约测试校验单一源；
    `build-release.yml` 接入 LLVM 工具链、DuckDB 载荷与 Cargo 依赖三类缓存；`supply-chain` 缓存
    `cargo-deny 0.22.2`／`cargo-audit 0.23.0` 二进制，命中时跳过源码编译；
  - 清理 `clean.py` 自称与“未迁移的 Python 门禁仍在 `.github/scripts/**`”等失实注释；新增
    `ADR-147`、审计报告 `docs/analysis/audit-2026-12-30-comprehensive.md` 与主账本
    FR-853／FR-854／T484／T485／Check 556／Check 557。

- **供应链安全修复：zbus／zvariant advisory 清零（RUSTSEC-2026-0740／0741，2026-12-30）**：
  - `Cargo.lock` 精确升级：`zbus 5.19.1→5.19.2`、`zbus 6.6.0→6.11.0`、`zvariant 5.15.1→5.15.2`
    （`zbus 5.19.2` 的 `zvariant ^5.15.2` 约束联动），连带 `zbus_macros`、`zbus_utils`、
    `zvariant_utils`、`zocket`、`zruntime` 补丁/匹配升级；无 `ignore` 条目、无新增依赖版本重复；
  - CI `platform-verification` 的 `supply-chain` 作业新增固定版本 `cargo-audit 0.23.0`
    全锁文件扫描（`cargo audit --deny yanked`），与既有 `cargo deny check` 互补：前者覆盖
    含未启用可选依赖的全 `Cargo.lock`，后者以空 `ignore` 证明 `lru 0.16.4` 等仅存在于
    未启用可选链、不进入解析图；
  - 修正 `deny.toml`／`Cargo.toml` 中指向不存在文件 `artifacts/audit-report-2026-12-30.md`
    的风险接受引用；验证证据落 `artifacts/supply-chain-verify-2026-12-30.txt`。

### 变更

- **并发上限与编排徽标与 Web 上限可配（z.F.028／FR-826，2026-12-30）**：
  - TUI：对话顶栏显示子代理并发徽标（`tui.subagent.concurrency`，取自 `SubagentRuntime::in_flight`
    ／`max_in_flight`，未接线不占位；`ChatExecutor::subagent_concurrency` 默认 `None`）；测试
    `chat_header_shows_subagent_concurrency_only_when_wired`；
  - GUI：composer 行显示子代理并发徽标（`subagent_concurrency_label`，`prepare` 刷新执行器读的
    `(在途, 上限)`）；测试 `subagent_concurrency_label_renders_when_present`；
  - Web：serve 活跃 turn 上限运行期可配 `WHCODE_SERVE_MAX_ACTIVE_TURNS`（钳制 1—8，缺省／空／
    非法回落默认 2，进程内首读一次 `max_active_turns()`），HTTP 槽位判定、自动化认领与事件循环
    共用；测试 `max_active_turns_from_parses_and_clamps`；
  - 新增 `tui.subagent.concurrency`／`gui.subagent.concurrency` ×16 套 i18n＋PO；矩阵 z.F.028 的
    TUI／GUI／Web 端转已对齐（CUI 保持部分；151 面：已对齐 89、部分 38；604 格：已对齐 270、部分 95）。

- **CUI `session cwd` 会话 cwd 切换（z.D.111／FR-836，2026-12-30）**：
  - 新增 `whcode session cwd --session <id> [--path <rel>]`：经 `whcode_app::session::set_cwd`
    设置或清除会话 cwd（工作区内相对路径校验，`..`／绝对路径／盘符拒绝；缺省或空恢复项目
    主目录）；JSON `session.cwd` 回显、人类输出 `cwd=<路径|(root)>`；表面 `session.cwd`
    登记（CUI 已实现，TUI／GUI／Web 按 `cli_local_admin` 排除）；
  - 测试 `session_cwd_sets_and_clears_relative_path`；矩阵 z.D.111 锚点更新（残余：按设备
    分组与设置页未接）。

- **tasks 组织态收口与时间线桶文案修正（z.L.057／z.M.086／FR-813，2026-12-30）**：
  - TUI Tasks 视图按阶段分组渲染（`task_stage_lines`：阶段标题 `— 阶段 {stage} · {count} —`＋
    任务行，阶段按名称排序、组内保持快照顺序、标题行不占计数；`tui.task.stage_group` ×16 套
    目录＋PO；`ViewTaskRow` 增 `stage` 字段）；
  - Web 任务视图增阶段分组 ↔ 时间线分桶切换（`#task-group-toggle`＋`timelineBucketKey`，
    九级阶梯与 locale 周起点同 GUI；偏好记 localStorage；`/api/tasks` 卡片带 `updated_at_ms`）；
  - 修正 GUI 时间线桶文案键映射：`thisWeek`／`lastWeek`／`thisMonth`／`lastMonth` 原拼接为
    下划线词条键缺失而回落原始键名，改由 `whcode_app::calendar::bucket_label` 显式映射
    （测试 `bucket_label_localizes_all_nine_ladder_keys`）；矩阵 z.L.057 四端转已对齐
    （151 面：已对齐 89、部分 38；604 格：已对齐 267、部分 98），z.M.086 锚点补记。

- **消息链接右键菜单 Web 端重判为已对齐（z.M.135／FR-812，2026-12-30）**：
  - 上游 `message-link-context-menu` 明确“在 ZCode 中打开”仅 Desktop PlatformProvider 提供，
    无 Desktop provider 的 Web 消费方保留既有打开回调；本仓 Web 即“在浏览器中打开”→分隔线→
    “复制链接”，资产测试补菜单顺序断言（打开 → 分隔线 → 复制）；
  - 矩阵 z.M.135 行与 Web 端转已对齐（151 面：已对齐 88、部分 39；604 格：已对齐 265、部分 100）。

- **CUI `task list` 人类摘要按阶段分组（z.L.057／FR-813，2026-12-30）**：
  - 人类可读摘要按 `by_stage` 阶段顺序分组列出活跃任务（组内最近更新在前，无活跃任务的
    阶段不占位），JSON 活跃行补 `stage` 字段；新增 `cui.tasks_stage` ×16 套目录＋PO；
    测试 `task_list_human_groups_active_tasks_by_stage`；
  - 矩阵 z.L.057 的 CUI 与 GUI 端转已对齐（GUI 时间线九级阶梯与 locale 周起点同 z.M.086）；
    TUI 未按阶段分组、Web 时间线分桶未接，面级保持部分。

- **会话行悬浮详情卡片（z.M.134／FR-813，2026-12-30）**：
  - 上游 `task-row-hover-details`：会话行悬停 300ms 后在右侧显示任务上下文——会话 cwd
    （缺省回落工作区根，GUI 主目录缩写为 `~`）、最近活动、任务进度、未读；会话 cwd
    缺省或等于工作区根时显示分支（含游离 HEAD）与暂存／未暂存／未跟踪计数；
  - GUI 用 iced `tooltip`（300ms 延迟）包裹会话行并展示 `session_hover_lines` 卡片；
    Web 增 `#session-hover-card`、300ms 意图、视口夹取、指针移入卡片不关闭、键盘聚焦
    延迟打开、触屏不打开、Escape／点击外部关闭；新增 7 键 ×16 套 i18n＋PO 同步；
    `ViewSessionRow` 增 `cwd` 字段（`whcode-platform::paths::abbreviate_home`）；
    矩阵 z.M.134 锚点更新（卡片已落，worktree cwd 独立 Git 查询与远程设备徽标仍未落，保持部分）；
    测试 `session_hover_lines_cover_task_context`／`index_page_ships_session_hover_card`。

- **思考档位控件补齐（z.K.123／FR-839，2026-12-30）**：
  - 上游 `chat-thought-level-control`：阶梯条按非关闭档位序列位置递增（关闭项不占位；自动／
    失效／关闭类零进度并保留占位；单档满条只读）；`Ctrl+T` 按声明顺序循环并回绕；
    文案可见时工具提示显示功能名，窄屏收起时显示当前档位文案；`aria-label` 用当前档位文案；
  - GUI 增 `thinking_ladder` 竖向分段条＋iced tooltip＋`Message::CycleThoughtLevel`（主修饰键+T）；
    Web 增 `#chat-thinking-ladder`、`thoughtLevelLadder`／`thoughtLevelNext`／`syncThinkingControl`
    与 `Ctrl+T` 监听；共享判定收在 `whcode_app::thought_level`（`llm` 重导出
    `thought_level_is_off`／`thought_level_ladder`／`thought_level_next`）；矩阵 z.K.123 转已对齐
    （151 面／604 格：已对齐 87 面／262 格），测试 `thought_level_ladder_counts_non_off_positions`／
    `thought_level_next_wraps_in_declared_order`／`ctrl_t_maps_to_cycle_thought_level`／
    `chat_page_ships_thought_level_ladder_and_cycle`。

- **任务空结果态（z.M.140／FR-812，2026-12-30）**：
  - 上游 `task-empty-result-state`：已绑定会话、无消息、无可见错误且不在运行／恢复阶段时，
    聊天区只显示轻量空结果提示，不把欢迎空态或 mode 胶囊解释成本轮内容；新建草稿仍展示欢迎空态；
  - GUI `chat_empty_result_state` 与 Web `syncChatEmpty`（`projectionReady` 门控）同口径，
    投影快照到达后同步刷新空结果态；新增 `gui.chat.empty_result` ×16 套 i18n＋PO 同步；
    矩阵新增 z.M.140（151 面／604 格），测试
    `chat_empty_result_state_follows_session_and_messages`／`chat_page_ships_task_empty_result_state`。

- **思考档位文案按上游词表本地化（z.K.123／FR-839，2026-12-30）**：
  - 上游 `chat-thought-level-control`：已知档位值（关闭类／开启类别名、minimal／low／medium／
    high／xhigh／max／ultra）走本地化词条，未知值回退剖面档位名或原始值；选中与提交保留
    原始 `value`；
  - 新增 `gui.chat.thinking.level.*` ×9 键 ×16 套目录＋PO；GUI 按钮组与徽标、Web 档位下拉
    共用同一词表（`whcode_app::llm::thought_level_label_key`）；测试
    `thought_level_label_key_maps_upstream_aliases`／`thought_level_label_localizes_known_values_and_falls_back`／
    `chat_page_localizes_thought_level_labels`。

- **`/btw` 进入共享斜杠目录（z.M.083／FR-815，2026-12-30）**：
  - 上游 `conversation-selection-side-chat`：`/btw` 是 `/side` 的等价别名并在 `/` 面板独立展示；
  - 共享目录 12→13 条，新增 `gui.slash.desc.btw` ×16 套目录＋PO；解析层早已支持 `side`／`btw`。

- **Composer 占位文案按状态分流（z.M.139／FR-812，2026-12-30）**：
  - 上游 `chat-composer-placeholder`：运行中提示可继续输入排队；新会话空消息显示完整能力提示；
    已有会话与投影等待期显示追问提示；
  - GUI `chat_placeholder_key` 与 Web `syncPromptPlaceholder`（`projectionReady` 门控）同口径；
    新增 3 键 ×16 套 i18n＋PO 同步；矩阵新增 z.M.139（150 面／600 格），测试
    `chat_placeholder_follows_running_and_history`／`chat_page_ships_stateful_composer_placeholder`。

- **ADR-115 终端边界补齐与测试修正（2026-12-30）**：
  - 输出缓冲补 64 KiB 字节上限（`TERMINAL_BUFFER_BYTES`）：单行超预算按字符边界截断、
    总量超限丢最旧并置 `truncated`（此前只按 500 行截断）；
  - 输入行上限改为按字节口径（4 KiB，字符边界收尾；此前按 4096 字符）；
  - 时间线分组测试的“今天”样本改用当前时间，消除本地 00:00—01:00 的午夜依赖；
  - 测试 `terminal_buffer_enforces_line_and_byte_bounds`、
    `terminal_input_is_capped_at_4kib_bytes_on_char_boundary`；
  - 未引用常量清理（`PREVIEW_HARD_CAP_BYTES` 等三个），`HEURISTIC_CHARS_PER_TOKEN` 接入
    估算回退分支。
- **004 锚点与 ADR 引用修正（2026-12-30）**：`z.M.065` 的 GUI／Web 锚点按事实改写（设置页
  无二级导航与搜索；Web 设置页为证书设置页，用量在首页上下文面板）；ADR-113 删去指向
  不存在文件的 `docs/guides/logging.md` 引用。
- **GUI 主视图窗控与窗口拖动修复（z.M.074／ADR-146，2026-12-30）**：
  - 真机缺陷：Windows 默认 GUI 的对话页主视图右上角没有最小化／最大化／关闭按钮，窗口无法拖动；
  - 修复：`panels::window_control_buttons` 统一自绘窗控三按钮（主视图、自动化／插件市场主视图、
    草稿态轻量顶栏共用，位于主菜单按钮右侧）；主视图顶栏（工作区状态行＋标题行）整栏参与拖动，
    并叠加 `window_drag_strip` 顶缘 24px 拖动带（在 `resize_bands` 之下，窗口顶角仍优先缩放）；
  - turn 运行期冻结门放行窗口拖动／缩放／窗控／系统菜单（运行期关闭不写草稿，避免等待连接锁）；
  - 修复主菜单覆盖层打开／关闭时分隔条控件 `ResizeHandle` 缺 `tag()` 导致的
    “Downcast on stateless state” panic（补 `tag() -> Tag::of::<FocusState>()`）；
  - 窗控贴边修订（同日第二轮）：`window_caption_bar` 将主菜单与最小化／最大化／关闭统一为
    46×32 列宽并紧贴窗口上缘与右缘，内容面板上内边距改 `SP_5`（与外层 `SP_2` 合计 32，
    不压住工作区内容）；顶边缩放带让出右上角窗控区、右边缩放带从窗控条下方开始；
  - 测试 `main_view_renders_window_controls_and_drag_strip`、
    `turn_running_keeps_window_actions_reachable`；ADR-146 修订记录与 z.M.074 矩阵锚点同步。

- **四端 `/` 斜杠命令候选面板（z.M.083／FR-815，2026-12-29）**：
  - 共享目录 `whcode_app::slash`（12 条本地命令＋技能／子代理候选过滤与补全，四端单一事实源）；
  - TUI：`/` 候选面板（Composer 上方最多六行、↑↓ 回绕、Tab 补全不提交、Enter 提交选中命令、
    Esc 关闭且草稿不变、运行中隐藏）；
  - Web：`#chat-slash` 候选面板（服务端注入共享目录 `#chat-slash-catalog`，命令／技能／子代理
    三组前缀过滤，选中只改输入框，不新增协议）；
  - CUI：`whcode slash list` 只读列出共享目录（新登记面 `slash.list`，其余三端按
    cli_local_admin 排除）；
  - 矩阵 z.M.083 四端转已对齐（`ui-matrix generate` 再生两份矩阵）；i18n 新增 3 键 ×16 套＋
    PO 同步；新增 TUI／Web／CUI 测试与布局契约锚点更新；
  - Web 首字符顿号纠正（上游 `slash-command-leading-dunhao-alias`）：仅真实输入 `、` 且位于
    全文开头空选区时替换为 ASCII `/`，粘贴／程序预填／正文中间位置不替换；测试
    `chat_page_normalizes_leading_dunhao_to_slash`。

- **`$` 技能 mention 的 `¥`／`￥` 触发别名（z.H.034／FR-820，2026-12-30）**：
  - 上游 `chat-input-yen-skill-alias`：`¥`／`￥` 只作为 `$` 触发别名，不改写手输字符；
    选择候选后末尾 token 统一替换为 `$name `；
  - 共享实现 `whcode_app::slash::skill_mention_query`／`apply_skill_mention`（GUI composer 委托），
    测试 `yen_and_fullwidth_yen_trigger_skill_mention_without_rewriting_input`。

- **Web 技能 mention 候选面板与 `¥`／`￥` 别名（z.H.034／FR-820，2026-12-30）**：
  - Web `chat.js`：`$`／`¥`／`￥` 触发技能 mention 候选（`mentionQuery`／`slashPickMode === "mention"`，
    复用 `/` 面板与共享模糊评分；选中只把末尾 token 替换为 `$name `，不改写手输字符；失败态
    `web.slash.skills_failed`）；
  - GUI `$` mention 候选改为共享模糊评分（`whcode_app::slash::skill_matches`）；
  - 矩阵 z.H.034 扩至 Web 已对齐（四端统计 254／159），资产测试 `chat_page_supports_yen_skill_mention_alias`。

- **斜杠候选模糊评分（z.M.083／FR-815，2026-12-30）**：
  - 上游 `slash-command-skill-suggestions` 的“复用现有模糊搜索＋统一评分”：共享模块新增
    `whcode_app::slash::fuzzy_score`（前缀 = 长度差；子串 = 100 + 下标；子序列 = 200 + 间隔 + 长度差），
    命令／技能／子代理按评分升序 → 目录顺序 → 名称排序，技能描述命中 +250 参与取小；
  - Web `chat.js` 的 `scoreFuzzy`／`rankSlashItems` 同口径；有 query 时全局键盘默认选中按统一评分
    选择最佳项（`slashNeedsBest`，同分取靠前）；TUI `slash_panel_enter_submits_selected_command`
    的过滤查询改为唯一前缀 `/hel`；测试 `fuzzy_score_ranks_prefix_substring_and_subsequence`／
    `command_matches_use_fuzzy_scoring_and_case_insensitive`。

- **007 全仓自审（第二轮，2026-12-29，扩审 DuckDB／SQL）**：
  - 审计与建议：`specs/007-whcode-full-self-audit-2/`（SB-001—SB-018 逐条批准并实施）；
  - SB-001 文档事实一致性三处（CONTRIBUTING 的 Python 句、SECURITY 影响版本、README 的 0.1.1 发布状态）；
  - SB-002 CHANGELOG 补齐 2026-12-28 之后提交，并立“提交即记录”约定；
  - SB-003 DuckDB MIT 许可随包：`docs/guides/third-party-licenses.md` 与 `package-windows` 的
    `THIRD-PARTY-LICENSES.md`；
  - SB-004 清理 `target/`（84 GiB）与旧版 DuckDB 载荷缓存（2.0.0 载荷与旧归档 255 MB）；
  - SB-005 `missing_docs` 补齐 `whcode-mcp`／`whcode-store`／`whcode-tools`（15／15）；
  - SB-006 台账工具生产区边界修正；SB-007 并行会话工作树纪律；SB-008 `prompt_snapshot` 措辞与 VARIANT 对齐；
  - SB-009 合并 Dependabot PR #31（tar 0.4.47、xcap 0.10.2）；
  - SB-010 标准基线头注核验日期；SB-011 验证链统一 `--skip extreme_scale`；
  - SB-012 补测试把 `whcode-app` 覆盖率拉回 ≥90%（coverage 复跑结果见 007 证据目录）；
  - SB-013 修复发布事实矛盾第二批（`release-checklist.md`、002 spec、`compatibility.md`、`greeting.rs` 注释）；
  - SB-014 TUI 指南与人工冒烟协议改为六视图；SB-015 CUI 手册删除已退役的 spec 与 runtime 命令；
  - SB-016 修复两处上游产品名字面量（`greeting.rs`／`error_banner.rs`，品牌契约红灯）；
  - SB-017 修正矩阵索引与运行时清单（`docs/matrices/README.md`／`runtime-inventory.md`）；
    SB-018 并行会话协议补“CHANGELOG 同批更新”。
- **004 四端对齐续批（2026-12-28—29，SB-002 补记）**：
  - GUI：无边框自绘标题栏与窗控（z.M.074／ADR-146）、消息链接右键菜单（z.M.135）、设置页供应商
    两栏布局（z.M.089）、计划审批边界卡（z.G.030）、面板宽度拖拽／键盘调节与变窄自动收起（z.M.072）、
    Composer `#` 会话 mention 候选面板（z.M.082）、二级顶栏任务名主标题（z.M.110）、MCP 服务器信任
    设置面（z.C.017）、活动历史目录（z.M.107）、生命周期 Hook 后台线程异步派发（z.J.043）、
    错误横幅与共享关闭指纹（z.M.079）、空态时段问候与建议提示（z.M.085）、Quickpick 兼容快捷键／搜索历史／
    分组显示更多（z.M.127）、自动化主视图顶栏与安全区对齐登记（z.M.122）、预览面板按现有 GUI／Web 口径收口
    （z.M.129）、差异查看器按 diff_fold 收口（z.M.123）、PDF／PPTX／Office 预览按 ADR-026 登记有意差异
    （z.M.124—126）、GUI／TUI 会话区布局补输入注入测试（z.M.068）、鉴权与 Origin 校验补测试证据（z.N.092）、技能锁与分发按 LIC-013 转有意差异（z.H.035）、路径与命令注入防护补测试证据（z.N.095）；
  - TUI／CUI／Web／MCP／app：TUI `/find` 命中列表与正文片段（z.M.080）、TUI assistant 正文最小
    markdown 投影（z.M.077）、CUI session diff 折叠差异视图（z.B.009）、Web 轮次导航 rail 与用户行
    复制入口（z.M.109）、Web 已发送行附件预览落点（z.M.108）、MCP 并行握手／OAuth／目录缓存收口
    （ZC-019）、技能发现路径补 `.zcode` 与 `.agents`（z.H.033）、平台主修饰键与快捷键（z.M.073）；
  - 平台与契约：Windows 构建号与桌面圆角口径（z.M.074／ADR-146 D5）、平台延时命令文本助手（z.J.043）、
    品牌字面量行级豁免、技能扫描文档注释断链修复、glob 并行同夹具测量证据、004／006 矩阵与 CI 证据回填。
- **Check 529 工具链 Python 禁令收口（2026-12-28）**：
  - BSD 证据通道的四个工作流移除系统 `python3` 安装；DuckDB 2.0.1 的 CMake 将 Python3 列为可选
    依赖（`find_package(Python3)` 非 REQUIRED），`bsd-duckdb.sh`／`package-freebsd.sh` 的版本记录改“不适用”；
  - `whcode-xtask toolchain-no-python` 新增工作流安装 Python 的检测与植入样本测试；
  - `build-release.yml` 的 ARM64 lane 按宿主架构只安装 aarch64-gnullvm 工具链，修复 x86_64-gnullvm
    工具链在 aarch64 宿主被 rustup 拒绝的缺陷；
  - `package-freebsd.sh` 的 TUI／Web 冒烟改为在仓库临时目录中对解包内容运行（安装验证仍在仓库外执行），
    以兼容 `tui-smoke`／`web-smoke` 的 `--exe` 路径边界校验。
- **005 REC-004 模块级增量（2026-12-28）**：
  - `architecture.toml` 新增 `max_public_methods_per_file = 24`（每文件公开函数上限）与 17 crate 全量
    57 条 `[[layer]]` 模块分层登记（根文件顶层模块按 SCC 凝聚后的拓扑层级；只允许引用同层或更低层，
    `#[cfg(test)]` 块不计）；
  - `whcode-xtask arch-check` 实现两项模块级判定并补 3 项单测；ZR-009／ZRC-009 收口勾选（CI 未运行
    按 ADR-037 登记缺口）。

- **005 REC-005 测试分层与 E2E（2026-12-28）**：
  - `tests/integration/` 新增六个端到端场景目标（会话创建与恢复、工具执行与审批、上下文压缩、分叉、
    steer 背压、投影迟到帧，共 9 项测试）与共享夹具 `e2e_support.rs`；每条路径含失败／边界断言。
  - 新增 `whcode-xtask e2e-scenarios [--list|--run] [--scenario <名或目标>]`（清单校验与运行入口）；
  - `.github/workflows/platform-verification.yml` 新增 `contract-tests` job 显式枚举全部契约目标与
    六个 E2E 场景；`tests/contract/README.md` 登记缺口（CI 未运行、BSD/ARM64 交叉检查排除、
    `--ignored` 稳定性实验不在路径）。

- **005 REC-013 GUI 组件化（2026-12-28）**：
  - `crates/whcode-gui/src/lib.rs`（17,179 行）拆为 12 个视图／组件模块＋`tests.rs`，根 `lib.rs`
    仅留模块声明与重导出；对外路径 `whcode_gui::*` 不变，拆分不改行为。
  - 可见性逐字段精确开 `pub(crate)`；守卫测试改为扫描全部生产模块；`architecture.toml` 移除
    gui 行数豁免（`arch-check` 豁免 6→5 条）；`docs/ui` 与 `docs/v4-refactor` 复审触发命令、
    `specs/001`／`003` 路径与 `specs/006` 台账同步。

- **004 四端矩阵清零与 I／K 域对齐（2026-12-27）**：
  - **四端未登记清零**：143 面／572 格全部有终态（未登记 225→0；已对齐 185、部分 151、
    缺 48、有意差异 27、不适用 161），每格有锚点或目标 FR；P3 ZA-027—030 与 ZA-035
    对账落账；`ui-matrix check` 与 `whcode4_parity` 通过。
  - **模型解析链修复（K 域，ZA-021）**：`LlmRequest.model` 此前未进请求体——GUI／Web
    模型菜单与 `--model` 在线不生效；新增 `resolve_model`（请求 model→剖面默认，目录
    非空必须成员，目录外显式 `invalid_state`），传输层与 Gemini 路径均用请求级有效模型；
    五协议终止原因归一、思考档位 RFC 7396 深合并；本地用量快照（`usage_anchor`，无锚点
    显空、未报告不补 0）。
  - **MCP 传输与目录（I 域，ZA-019）**：Streamable HTTP 支持 SSE（`parse_sse_messages`
    有界 64）、版本协商四版本（2024-11-05／2025-03-26／2025-06-18／2025-11-25）、握手
    取消令牌透传、OAuth PKCE S256 安全原语（RFC 7636／8707）与可撤销 `TokenCache`、
    工具目录四重上限 LRU 缓存（turn 接线待批）。
  - **P4 差异重判（ZA-031—034）**：内嵌浏览器预览维持（ADR-026 禁 WebView）、双端设置
    语义转对齐方向（新开 ADR）、插件能力设置转静态只读展示（下一批）、凭据静态加密
    新开 ADR 评估本地密文库。

- **REC-001 设计系统四端消费与 004 补登（2026-12-27，005 ZR-008／ZR-010）**：
  - **单一事实源**：`whcode_domain::design_tokens` 的 `TypeRole`／`Radius`／`Elevation` 为数值
    单一源，`theme_tokens::spec` 的圆角与字号常量改由其派生；新增 `Emphasis` 与
    `TypeRole::terminal_emphasis`／`Elevation::terminal_border`。
  - **Web CSS 由 token 生成**：`whcode-web::web_css` 渲染 `styles.css` 的 token 生成区（哨兵
    包裹，`examples/gen_web_css` 再生，`assets.rs` 契约测试逐字节断言）；Web `--text-*` 对齐
    `TypeRole`（2xs 10→9、xs 12→10、sm 13→12），eink 圆角保持 0px，四套既有铁律色值零改动。
  - **终端**：TUI 以 `terminal_emphasis` 给标题／列标题加粗或变暗；CUI `format::Styler` 的字重
    改由同一映射驱动（强调粗体、弱化变暗；ADR-041 非颜色 ANSI，管道／`NO_COLOR`／`TERM=dumb`／
    `--json` 门控不变）。
  - **004 补登（REC-011／ZA-041）**：六面入矩阵（143→149 行、572→596 格）——数据与可观测性、
    工程基础设施三群、客户端平台记部分；Office 与 Computer Use 孵化、浏览器运行时、账户与
    权益记有意差异；新增 LIC-016—LIC-019；z.M.117 改有意差异。

- **ZCode 4.2.0 源码级研判落地（2026-12-27，005 建议书 P1 增量；REC-003／004／006／011）**：
  - **用量事实**：schema v53 增 `model_usage`／`tool_usage`／`turn_usage` 三个**只读视图**
    （事实源是 `events`，不物化、无写通点，可重放）；`whcode-store::usage` 四个有界读取
    入口；`whcode_app::usage::usage_report` 四端同源映射与 `GET /api/usage` 只读端点
    （合计＋最近 turn，有界，缺参显式报错）。视图不计数 `TABLE_COUNT`、不随导出迁移、
    不进入清理清单；Web 上下文面板与 TUI／GUI 顶栏徽标同步显示用量合计（16 套目录）。
  - **命令只读分级**：`whcode-tools::command_risk` 三级分类（只读／工作区写／未识别）——
    `git` 按子命令细分、借旗标启动他者判未识别；结果只进审批 `display_reason`，
    **不改变** ADR-070 的审批姿态（放宽须用户批准 + ADR）。
  - **统一 patch 工具**：`whcode-tools::patch` 手写 unified-diff 解析与全有或全无应用器；
    `apply_patch` 注册为默认延迟工具（多文件写、换行保真、路径逃逸／`/dev/null`／重复
    文件段／超 256 KiB 一律拒绝），`turn.rs` 为其多文件写补前像登记（FR-776），ACP 归 `edit`。
  - **架构约束机器执行**：根 `architecture.toml` ＋ `whcode-xtask arch-check`：17 crate
    依赖双向对账、依赖图禁环、源文件行上限 6000、公开函数上限 24，豁免必须带
    reason／review 且须命中现行违规；修正原实现“先匹配豁免后判限额”使陈旧检测失效的缺陷。
  - **边界登记**：ADR-142 登记五项公理／平台边界候选（平台扩容、扩展进程、用量视图升
    物化、成本估算列、004 重开改判）与触发条件，不修订任何现行条款。
- **工具链铁律与全仓升级（2026-12-26，ADR-141／ADR-069 追加修订，用户指令）**：
  - **铁律**（ADR-141，公理 `COH-A4-04`，门禁 `whcode-xtask toolchain-llvm-only`）：Windows 构建链
    全部环节只用 LLVM 系列（rustc gnullvm ＋ llvm-mingw 的 clang／lld／llvm-ar），GNU 组件零容忍；
    **MSVC 工具链通道淘汰**（`.cargo/config.toml` 删除 msvc 目标段、CI 不再安装或引用 msvc 工具链名、
    `package-windows` 的 `supported_arch` 收缩为 gnullvm 两种）。例外：DuckDB 官方 MSVC 编译的
    C ABI 载荷是库不是工具链，`vendor/duckdb/**` 的 msvc 标识保留（R4）；BSD 证据通道的系统包
    编译器登记豁免（R5）。
  - **ARM64 改原生 LLVM**：上游 `aarch64-pc-windows-gnullvm` 已是 Tier 2 with Host Tools
    （1.100.1／1.101.0 manifest 均含宿主包），llvm-mingw 20261215 亦提供 aarch64 宿主包
    （SHA256 `229e7ee3…47bc6`）；故由 ADR-074 的 aarch64-msvc 主机交叉改为 aarch64-gnullvm
    原生宿主构建，ADR-074 追加修订记录。CI 引导链改为“装锁定 gnullvm 工具链 → rust-lld 链接
    引导构建 xtask → xtask 按宿主架构装 llvm-mingw”，全程不依赖 msvc。
  - **Rust 1.100.1 → 1.101.0**（上游 2026-12-24 发布）：`rust-toolchain.toml` 与 CI 全部同步，
    workspace `rust-version` 升至 `1.101`；1.101 新 lint（`let_underscore_drop_guard`）与语法收紧
    由全量 clippy／构建兜底，`std::vec::from_elem` 弃用经检索确认未使用，`#[optimize]` 待测量后另评。
  - **llvm-mingw 20261104 → 20261215**：`setup-windows-llvm` 改为双架构 profile（x86_64／aarch64
    各自的归档、SHA256、字节数、驱动名与 rustup 工具链），常量以结构体收口防漂移。
  - **依赖升级**：tokio 1.54.2 → 1.55.0；russh 0.65.4 → 0.67.1（`Config` 改 `#[non_exhaustive]`，
    SSH 适配层改为 `default()` 后逐字段赋值）；其余直接依赖经核实已是最新；
    CI action 清单刷新（cross-platform-actions v1.9.0、codeql-action v4.39.7）。
- **spec 视图与命令面退役（2026-12-19，TB-22 第七批／ADR-131）**：删除 `view.spec`、
  `spec.status`（含顶层 `whcode status` 与 `GET /api/status`）、`spec.next`／`validate`／
  `analyze`／`converge`／`force-advance` 的 SurfaceEntry，CUI `spec` 子命令与 `status`，
  Web 六条路由，GUI spec 视图与操作模式，TUI spec 视图与五个键位，`ViewId::Spec`
  （视图数 7→6，切换键为 `1`—`6`），以及 `whcode-app::spec` 模块（`spec.rs` 与
  `spec_cmd.rs`）。`whcode-speckit` 解析／校验引擎与 `whcode-xtask coherence` 内部门禁保留。
  删除前状态归档于 tag `archive/spec-surfaces-2026-12-19`。相关 i18n 键待统一清理。
- **runtime 命令面退役（2026-12-18，TB-22 第六批／ADR-131）**：删除 `runtime.list`、
  `runtime.status`、`runtime.enable`、`runtime.disable`、`runtime.install` 五个 SurfaceEntry、
  CUI `runtime` 子命令、Web 五条路由与 GUI 操作模式；保留 runtime 声明清单、执行引擎、
  doctor／快照读取与 `runtime_state` 表。删除前状态归档于 tag
  `archive/runtime-commands-2026-12-18`。相关 i18n 键待统一清理。
- **运行时视图退役（2026-12-18，TB-22 第五批／ADR-131）**：删除 `view.runtime` 的
  SurfaceEntry、`ViewId::Runtime`（视图数 8→7，数字键切换收缩为 `1`—`7`）、GUI 运行时
  面板与状态字段、TUI／Web 映射；runtime 的声明清单、执行引擎与 doctor 读取保留，
  `runtime.*` 命令面按下一子批处理。删除前状态归档于 tag
  `archive/admin-surfaces-runtime-view-2026-12-18`。相关 i18n 键待统一清理。
- **前像视图退役（2026-12-18，TB-22 第四批／ADR-131）**：删除 `view.preimages` 的
  SurfaceEntry、`ViewId::Preimages`（视图数 9→8，`8` 键切运行时）、GUI 命令面板项、
  TUI／Web 映射与 Web `GET /api/preimages` 路由；前像生成与 `session.restore`／`rewind`／
  `fork` 保留，TUI 的 `V` 恢复键改为全局可达（不再依赖前像视图）。同时清除台账批次遗漏的
  两条 `/api/ledger` 前端映射。删除前状态归档于 tag
  `archive/admin-surfaces-preimages-2026-12-18`。相关 i18n 键待统一清理。
- **充分性视图退役（2026-12-17，TB-22 第三批／ADR-131）**：删除 `view.coherence` 的
  SurfaceEntry、`ViewId::Coherence`（视图数 10→9，切换键为 `1`—`9`）、GUI 命令面板项、
  TUI／Web 映射、Web `GET /api/coherence` 路由与视图读取；`whcode-xtask coherence`
  内部门禁与应用层只读查询保留。删除前状态归档于 tag
  `archive/admin-surfaces-coherence-2026-12-17`。相关 i18n 键待统一清理。
- **台账视图退役（2026-12-17，TB-22 第二批／ADR-131）**：删除 `view.ledger` 的
  SurfaceEntry、`ViewId::Ledger`（视图数 11→10，切换键重排为 `1`—`9`、`0`）、GUI 命令
  面板项、TUI／Web 映射与 Web `GET /api/ledger` 路由；`whcode-xtask coherence` 内部门禁
  与台账聚合用到的应用层只读函数保留。删除前状态归档于 tag
  `archive/admin-surfaces-ledger-2026-12-17`。相关 i18n 键待统一清理。
- **交付物独立视图退役（2026-12-17，TB-22 第一批／ADR-131）**：删除 `view.deliverables`
  的独立登记、Web `/api/deliverables` 端点与对话页交付物卡片，以及 TUI／Web 的对应映射；
  `present_deliverables` 工具、交付物数据与台账聚合保留（台账内的交付物节归后续 ledger
  批次）。删除前状态归档于 tag `archive/admin-surfaces-deliverables-2026-12-17`。
  相关 i18n 键暂留目录，待 i18n 清理批次统一删除。
- **归档说明（2026-12-20）**：上述七枚 `archive/*` tag 均指向退役前基线 `fb33c591`。
  七批在同一工作树交错实施，无法事后拆分为逐批历史，故共享同一归档基线；
  恢复任一退役面时从该 tag 检出，再按需保留其它面。相关 i18n 键已于同日统一清理。
- **UI 面登记表与矩阵生成器（2026-12-17，T482／FR-851／ADR-131）**：新增
  `docs/matrices/ui-surface-registry.toml` 作为单一事实源，`whcode-xtask ui-matrix
  check／migrate／generate` 校验并生成 `zcode4-ui-parity.md` 与 `feature-parity.md`；
  能力矩阵的“部分”统一更名为“已排除”；矩阵 v2 以四端状态登记，123 个面中 312 个端单元
  显式标为未登记。
- **NFR-205／NFR-206 迁 Rust，删除 `measure-nfr-budgets.py`（2026-12-16，ADR-130）**：
  nfr205（真实控制台 TUI 空闲 10 s CPU ≤ 0.5%）由 pywin32 `AttachConsole` 改为
  portable-pty（ConPTY）驱动 TUI＋sysinfo 采样，判据只取空闲窗口，`q` 响应记入 `quit_via_q`
  （ConPTY 下 crossterm 按键投递不稳定，实跑 0.0% PASS）；nfr206（流式期间 CPU ≤ 8%）
  改为测试进程内 sysinfo 自采样并打印 `cpu_pct_overall`，`whcode-xtask measure-nfr-budgets`
  用 `run_capture` 解析（实跑 0.177% PASS、满喂容量 770760 chunks/s/核）。CI 两步均改走
  Rust，`PYTHON_ALLOWLIST` 收缩到仅 `gui-probe.py`。Check 529 仍保持 missing（`gui-probe.py`
  未迁）。
- **多模态附件进模型请求与 PDF 页数（2026-12-16，T463／FR-833／ADR-128／ADR-129）**：
  `LlmMessage` 增 `images`（`ImageAttachment`，png／jpeg／webp），五种线协议按各自形状编码
  ——OpenAI 兼容与 Cohere v2 `image_url` Data URL、Anthropic `image` 源块、Gemini
  `inline_data`、Ollama 消息级裸 base64；空 `images` 时请求体与纯文本时代逐字节一致。
  `whcode_app::attachments` 新增 `AttachmentSpec`（工作区路径／内联字节）与
  `prepare_attachments`：数量 10、单件 5 MiB、图片总量 20 MiB、魔数闭集；PDF 用
  `lopdf =0.48.0`（默认特性关闭）只读页数，>10 页转引用文字提示分页读取，解析失败标
  “页数不可读”不猜页数；文本／视频／Office 转引用文字。turn 把图片放进 user 消息、
  引用文字并入提示词，`TurnStarted` 只记 `attachments` 与 `attachment_bytes`（图片内容
  不进事件）；`validate_message_images` 拒绝非 user 消息带图。四端入口：GUI 发送把附件
  路径交给应用层读取、TUI `/attach`／`/detach`、CUI `llm run --attach`、Web 新增
  `POST /api/attachments` 进程内暂存（40 MiB／64 件、每会话 20 MiB、FIFO、重启丢失，
  该路由请求体上限单独放宽到 7 MiB）＋ `/api/llm/run` 以 `attachment_ids` 引用＋对话页
  文件选择上传。附件一次性消费（turn 结束即移除）。取证：`whcode-llm` 协议 31 项、
  `whcode-app` attachments 10 项与 turn 端到端 1 项、`whcode-web` 8 项；16 套语言新增
  6 键并同步 PO。**已知差异**：PDF 与文本附件只给引用文字（未内置文本抽取），在
  `docs/ui/chat-file-attachments.md` §3 登记。

- **Web 真浏览器验收迁 Rust CDP（2026-12-15，决策 2／10；Check 294／FR-618）**：
  `web-ui-check.py`（Playwright）删除，由 `whcode-xtask web-a11y-check` 承接——chromiumoxide
  驱动系统 Chrome，用 CDP 派发真实按键完成 tablist 键盘循环（方向键／Home／End 回绕）、
  RTL 方向反转、`:focus-visible` 与 `setInterval` 不新增断言；`web-mobile-check` 同批收口
  三视口（390×844／360×800／768×1024）× `/` 与 `/chat.html` 的无水平溢出与 ≥44px 命中区
  （复选框按其包裹 label 计）。CSS 触摸档从 ≤767px 扩到 ≤1023px 含平板。两者共用
  `web-cdp_common`（serve 生命周期＋按键注入＋JS 求值，`--features web-cdp` 特性门控）；
  `platform-verification.yml` 的 tablist 与新增移动视口步骤改走 Rust，不再安装 Playwright。
  本机实跑：a11y 38 项断言 GO、mobile 三视口 × 两页 GO（`artifacts/web-ui-ci/summary.json`）。
  已知限制：证据截图改为视口捕获（整页捕获会扰动视口且不恢复）。

- **Web 移动适配与 Rust CDP 检查（2026-12-15，决策 10／12）**：修复 ≤767px 抽屉被末尾
  860px 规则覆盖成整屏的级联缺陷；新增 100dvh、安全区内边距、触摸目标 ≥44px、iOS 聚焦
  16px 防缩放、横屏压缩与 `scroll-padding-block-end`。新增 `whcode-xtask web-mobile-check`
  （`--features web-cdp`：chromiumoxide＋tokio），用系统 Chrome 在 390×844／360×800／768×1024
  三视口逐页断言无水平溢出与命中区尺寸，失败落截图与 JSON 报告。前端预算仍达标
  （CSS gzip 6918 B）。
- **编辑入口四端消费 canEdit（2026-12-15，T464 续／FR-834）**：新增
  `whcode_app::edit::chat_edit_plan`——以 `MSG-<seq>` 为输入，先读投影确认 `can_edit=true`
  （最后一条用户消息且无进行中回合），再返回回退计划；非最后一条、已回退与非法 ID 一律拒绝。
  Web 新增 `POST /api/chat/edit`（只给计划）与对话页“编辑”按钮（发送前先
  `POST /api/rewind` 再走既有发送）；CUI 新增 `session edit --session --message`（回退与
  发送复用 `session rewind`／`llm run`）。编辑保留性测试断言消息表条数不变、被编辑消息仍在
  存储、有效区只剩前轮。取证：app 511／web 109／bin 204／domain 92 全绿，16 套目录同步 PO；
  `docs/ui/user-message-plain-text.md` 与 `docs/ui/conversation-turn-navigator.md` 改为实现，
  T464／Check 536 勾选。差异：TUI 无对话视图；Web 独立 rail 属桌面专属，未复制。
- **覆盖率转绿与 CA 校验缺陷修复（2026-12-15）**：`whcode-xtask coverage` 在隔离树实跑
  app 90.01%（26073/28968）、store 90.52%（12366/13661），双 crate 均达 90% 阈值；
  新增 5 项 cert 测试覆盖缺失文件、损坏设置、system 档位与种子清单补写路径。
  同时修复 `validate_ca_pem` 对追加 CA 的“错误的空”：非空但不含 CERTIFICATE 块的文本
  原先被当作“无追加”接受，现返回 parse_error（空文件仍表示无追加）。
- **开源治理与供应链（2026-12-15）**：新增 `CODE_OF_CONDUCT.md`（Contributor Covenant 2.1）；
  新增 `deny.toml`（cargo-deny：advisory／license／bans／sources；许可白名单＋两条带理由的
  Linux 开发期 copyleft 例外），CI 新增 `supply-chain` job；修复 26 处 rustdoc 断链／
  私有项链接与 HTML 标签解析问题，为 `RUSTDOCFLAGS=-D warnings` 文档门禁铺路。
  `cargo deny check` 本地实跑：advisories／bans／licenses／sources 全通过。
- **工作区 Git 写面四端落地（2026-12-15，T465 续／FR-835）**：暂存与提交写面下沉应用层
  ——`whcode_app::workspace::stage_paths`／`commit` 先校验（路径：工作区相对、无控制字符、
  ≤256 条排序去重；说明：≤200 字符、仅换行与制表符），审计先于执行（`git_stage`／`git_commit`，
  提交说明只记长度），固定脚本经 stdin 收数据（`git add --pathspec-from-file=-`、
  `git restore --staged --pathspec-from-file=-`、`git commit -F -`），不拼 shell；状态查询同口径
  下沉 `query_status`。四端入口：GUI 顶部 Git 浮层（逐条暂存／取消、说明→确认两段式、写后刷新
  一次）、Web `GET /api/workspace/status`＋`POST /api/workspace/git/stage|commit`（Diff 视图
  Git 区，提交缺 `confirm` 只预览）、TUI `g`／`G` 输入路径、`c` 输入说明后 `y` 确认（输入前
  显示一次状态摘要）、CUI `session git-stage|git-commit`（提交默认预览、`--yes` 执行）；面
  `workspace.git.stage`／`workspace.git.commit` 四端已实现，`docs/matrices/feature-parity.md`
  两行与 `docs/matrices/zcode4-ui-parity.md` 同步，`docs/ui/workspace-header-structure.md`、
  `docs/ui/task-file-change-summary.md` 登记入口与复审触发。**回归发现**：`actor_with_all_capabilities`
  漏 `WorkspaceManage` 会让本地写面运行期必然权限拒绝（CUI `worktree-add` 同受影响），已补并加
  断言。取证：app 504／gui 126／web 108／bin 203／tui 84／domain 92 全绿，`frontend-parity`、
  `layering`、`tui-cui-parity` 契约通过，16 套语言目录同步 PO，前端预算达标。T465／Check 537
  勾选。
- **Python 迁移：品牌资产与字体子集（2026-12-14，T457／FR-828）**：新增 `whcode-xtask
  brand-assets` 与 `subset-fonts`（`--features assets`：image／ico／roxmltree；allsorts
  原生 CFF 子集保 OTF 格式，ttf-parser 做字符→字形映射，自校验断言字符集全部保留），
  删除 `.github/scripts/make-brand-assets.py` 与 `subset-fonts.py`；字体子集由 7.68 MiB
  （8958 码位）降至 6.24 MiB（10567 码位），`brand-assets --check` 与 `subset-fonts --check`
  均报告一致。隔离树复验：`whcode-gui` 125 通过、`whcode-web` 107 通过、python-inventory
  台账一致。`requirements-dev.txt` 移除 fonttools。
- **工具链与依赖更新（2026-12-14，全量复核）**：Rust 1.100.0 → 1.100.1（ADR-069 追加修订
  记录）；`cargo update` 升级 semver 兼容依赖（rustls 0.23.49、tokio 1.54.2、serde 1.0.230
  等）；rustls 加密提供者由 ring 切换为 aws-lc-rs（0.23.48 起 ring 提供者因缺少后量子算法
  被弃用，aws-lc-rs 已由 russh 带入工作区）；CI action 清单刷新（codeql-action v4.39.6、
  freebsd-vm v1.6.1，工作流 SHA 与版本注释同步）；doctor 的
  `max_temp_directory_size_mb` 默认 512 MiB，并移除日志中的假 API Key 字面量。

- **GUI 附件拖拽与预览（2026-12-14，T463 续）**：窗口 `FileDropped` 按注入的工作区根归一为
  相对路径后入附件（越界／未注入根显式反馈）；附件标签按落点进只读预览面板，不可预览类型与
  未接入预览器显式反馈；`media::read_attachment_bytes` 做工作区校验与单件上限（超限不截断）。
  2 项 gui 与 3 项 app 测试通过。上传进模型请求、PDF 页数分支与图片对话框预览未取得。
- **分享撤销两段式（2026-12-14，T474 续）**：`plan_revoke`＋`revoke_export_confirmed` 只删除
  `kind = whcode-session-share` 且自校验和匹配的文件，令牌不符或文件改动即拒绝；CUI
  `session share-revoke` 与 Web `/api/sessions/share/revoke/plan|revoke` 接入同一两段式，GUI
  导出成功后可预检并确认撤销。2 项 app、1 项 CUI、1 项 web 测试与 gui 125 通过。服务端 TTL
  不适用（本地导出无上传）。T474／Check 546 勾选。
- **文件关联注销与执行器（2026-12-14，T476 续）**：新增 `unregistration_plan`、
  `CommandRunner`／`apply_commands`／`StdCommandRunner`（顺序执行、首条失败即停、不经 shell、
  空 argv 拒绝）；3 项测试通过。真实注册执行与回滚证据、单实例投递未取得。
- **FreeBSD 后台 shell 用例前置（2026-12-14，CI）**：两个后台任务测试按既有
  `governance_executes_in_workspace_when_bash_available` 同口径，git-bash 不可用时显式跳过并
  打印原因；修复 `platform-freebsd` 上 `-p whcode-bin` 的 2 项失败。推送后 CodeQL 重新分析，
  Code Scanning 复跑 0 条 open 告警。
- **GUI 附件选择面板（2026-12-14，T463 续）**：`whcode-gui` 新增附件入口与选择面板，候选与
  `@ 文件` 同源（未接入索引时显式提示），按路径去重、上限 10 超限拒绝并反馈、类别 chip 可移除；
  11 个 `gui.attachment.*` 键 ×16 套文案并同步 PO。gui 123（新增 2 项）通过。拖拽与预览见下条；
  上传进模型请求与 PDF 页数分支未取得。
- **Web 会话分享两段式（2026-12-14，T474 续）**：`POST /api/sessions/share/plan|export` 接线，
  预检不写盘、携带 `confirm_token` 才导出且限定工作区相对路径；登记表 Web 列翻实现并置
  `PreviewConfirm`，矩阵同步。3 项 web 测试通过。撤销裁决见下条；撤销入口与服务端 TTL 未取得。
- **文件关联命令计划（2026-12-14，T476 续）**：`whcode-platform::file_association` 新增
  `registration_plan` 与 `windows_commands`／`_for`，把登记／注销动作展开为 `reg.exe` 逐段
  argv（HKCU／HKLM），字符集校验后跳过非法条目；只构造参数、不执行。6 项测试通过。实际注册
  执行、单实例投递、更新签名链未取得。
- **会话详情二级顶栏（2026-12-14，T465 续）**：会话详情顶部显示“项目 › 当前视图”面包屑，
  点项目名保存草稿、清除选中并回到会话列表。gui 121（新增 1 项）通过。暂存／提交写面未取得。
- **Composer 编辑态文档（2026-12-14，T464 续）**：`docs/ui/composer-edit-mode.md` 登记可编辑性
  单一裁决、预填／取消、先回退再重发、可选重置文件与事件不改写，并列 Web／CUI 入口缺口。
- **日志导出与保留文档（2026-12-14，T475 续）**：`docs/desktop/log-export-retention.md` 登记已落的
  脱敏与追踪级别，以及已取得的保留策略、导出界面缺口和将来最小约束。
- **数据目录文档（2026-12-14，T476 续）**：`docs/desktop/configurable-data-directory.md` 登记当前
  目录口径、迁移计划的路径互斥／版本校验／备份回滚，以及真实执行与配置入口的缺口。
- **文件关联面文档（2026-12-14，T476 续）**：`docs/desktop/open-file-with-zcode.md` 登记关联纯
  模型（类型闭集、启动参数有界、最近聚焦窗口）、`registration_plan`／`windows_commands` 命令
  计划与字符集校验，以及未取得的注册执行、单实例投递。
- **会话索引文档（2026-12-14，T461 续）**：`docs/v4-refactor/14-sessions-index.md` 登记索引
  字段、过滤／排序／分页／内容检索行为与投影绑定，列出手机对照与增量更新的缺口。
- **时间线权威文档（2026-12-14，T461 续）**：`docs/v4-refactor/16-timeline-authority-plan.md`
  登记“事件是权威、终态映射封闭、空轮保留、迟到旧轮不抢占、停止不算完成”的规则与缺口。
- **Composer 对等文档（2026-12-14，M5 域）**：`docs/v4-refactor/m5-composer-parity.md` 按能力
  对照 GUI／Web／TUI 的 composer（输入、取消、模型、档位、计划／权限模式、@ 文件、附件、
  编辑、草稿），登记差异理由与复审触发。
- **V4 协议规范文档（2026-12-14，T461 续）**：`docs/v4-refactor/10-protocol-spec.md` 登记快照／
  增量／恢复／错误四类帧、六种应用结论（applied／duplicate／gap／epoch_mismatch／
  schema_mismatch／no_base）、版本与行身份口径，以及多端并发订阅的缺口。
- **手机远控边界登记（2026-12-14，T477）**：`docs/web-remote-control/` 两份文档登记远端主机
  一键更新与事件推送的边界（默认关闭、不新增公网监听、推送非事实源、确认后同目标重试），
  明确不排期、不进入验收。
- **V4 投影面文档（2026-12-14，T461 续）**：`docs/v4-refactor/02-projection.md` 登记投影行类型、
  快照／增量协议（schema v4）、轮次文件摘要、批次活动计数与 `can_edit`，列出
  `activeInputClientId`／`replacementKind` 缺口与两端 schema 同步的复审触发。
- **子代理模型覆盖、分享与反馈面文档（2026-12-14，T470／T474／T475 续）**：
  `docs/subagents-built-in-model-overrides.md` 登记三态互斥、Flash 规则、用户级持久化与推送口径；
  `docs/conversation-share-v1.md` 登记包格式、脱敏边界、降级分组与两段式确认；
  `docs/feedback-simplified-flow.md` 登记模型块与计数白名单。
- **思考档位与 API Key 输入面登记（2026-12-14，T469 续）**：`docs/composer-model-thinking.md`
  登记档位声明顺序、失效留空、选项地图与两端控件；`docs/settings-model-provider-api-key-input.md`
  登记凭据只引用环境变量及将来输入面的最小约束（默认遮蔽、显式查看、不裁剪、错误不含密钥）。
- **工作区顶栏与文件变更摘要面登记（2026-12-14，T465 续）**：`docs/ui/workspace-header-structure.md`
  与 `docs/ui/task-file-change-summary.md` 登记顶栏状态行、Changes／Git 浮层、变更条目上限与
  前端不直连数据库的结构，并列二级顶栏与暂存／提交的缺口。
- **轮次导航与用户消息面登记（2026-12-14，T464 续）**：`docs/ui/conversation-turn-navigator.md`
  与 `docs/ui/user-message-plain-text.md` 登记 rail 阈值／几何、用户消息纯文本渲染、编辑计划、
  `can_edit` 单一裁决点与回退不改写事件的语义。
- **Composer 附件面登记（2026-12-14，T463 续）**：`docs/ui/chat-file-attachments.md` 登记附件上限
  10、类型分类、预览路由、MIME 规范化与编辑重置的已落行为，以及选择 UI／上传接线／PDF 页数
  分支的缺口。
- **会话摘要面板登记（2026-12-14，T462 续）**：`docs/ui/chat-summary-panel.md` 登记四类胶囊
  顺序、Changes 与 Git 分离、Activity 批次计数与停止只在详情、Todo 快照与批次边界，以及
  手机端不排期的差异。
- **子代理会话目录登记（2026-12-14，T470 续）**：`docs/subagent-session-directory.md` 登记
  WHCode 无独立子代理会话目录（运行记录只在父运行时登记表，模型覆盖在用户级配置），含差异
  理由、将来最小约束与复审触发。
- **node-repl 登记（2026-12-14，T471 续）**：`docs/mcp-stateless-node-repl.md` 登记 WHCode 无
  node-repl 工具面、裸引用提醒无落点及将来引入的最小约束；技能扫描分级诊断不变。
- **数据目录迁移计划（2026-12-14，T476 续）**：`whcode_app::data_directory` 纯裁决——源与目标
  非空、不得相同、不得互相包含（防递归复制与覆盖源）、源版本必须匹配；产出有序步骤
  （校验源→备份→复制→校验目标→切换）、备份路径与失败回滚计划。3 项测试通过。系统关联注册、
  迁移的真实执行与回滚、更新签名校验链未取得。
- **受管 worktree 创建执行面（2026-12-14，T466 续）**：CUI `session worktree-add <name>
  [--branch <分支>] [--yes]`——目录名单个普通分量、目标已存在拒绝、分支名脚本安全校验、
  默认预览、`--yes` 执行；`workspace.manage` 能力、审计先行（`worktree_add`）、gitbash 运行时
  执行 `git worktree add`，成功后重列清单。面 `worktree.add` 登记，矩阵同步；
  `docs/git/worktree.md` 记录限制。bin 201、cui 32、domain 92、frontend_parity 10 通过。
  会话 cwd、设备分组设置页与异步删除未取得。
- **投影用户输入行带 can_edit（2026-12-14，T464 续）**：投影 schema 升至 v4，用户输入行新增
  `can_edit`（additive），由 `edit::can_edit_user_message` 单一裁决——最后一条用户输入且无
  进行中回合为真；`projection.js` 常量同步。2 项投影测试（最后一条／进行中）与 app 491、
  web 102 全绿。Web／CUI 编辑入口消费该字段未取得。
- **侧栏收起与主视图安全区生效（2026-12-14，T479 续）**：GUI 顶栏提供侧栏隐藏／显示切换；
  收起时不渲染侧栏、不预留 264px，主视图顶栏左侧按状态让出 120px 安全区，展开归零且可逆。
  gui 120（新增 1 项）通过。自绘窗控的实际启用与插件市场数据源未取得。
- **供应商目录差异登记（2026-12-14，T468 续）**：`docs/builtin-provider-maintenance/` 四份文档
  与 `docs/coding-plan/` 一份文档登记 WHCode 口径——供应商目录只来自用户级剖面（ADR-031），
  不内置模型名、revision 或上下文参数；Gemini 只有 `gemini` 一个 `api.type`；TokenHub／海外
  加油包默认关闭、凭据只经环境变量且不落库不进日志。内置目录与两个 `api.type` 入口未取得。
- **Web 对话面思考档位下拉（2026-12-14，T469 续）**：档位选项来自 `/api/llm/models` 的
  `thought_levels`（声明顺序，“自动”为空值不请求，默认取 `thought_level_default`，未声明
  即隐藏），提交时非空档位写入 `thinking_level`；静态断言测试覆盖控件、目录字段与请求字段，
  web 101 全绿，前端预算通过。API Key 输入面与非 OpenAI 兼容协议档位形状未取得。
- **GUI 会话分享两段式确认（2026-12-14，T474 续）**：`whcode_gui::ShareSource` 由装配根实现
  （同一工作区连接），顶栏“分享”入口在选中会话时出现；确认面板显示事件／任务计数、截断与
  降级条数，确认才凭预检令牌导出，取消不生成包。导出固定为工作区相对路径
  `.whcode/share/<session>.json`，装配根拒绝绝对路径／`..`／越界与已存在目标，并创建父目录。
  10 键 ×16 套文案并同步 PO。gui 119、bin 201、domain 92 通过。Web 分享确认路由与撤销／删除
  确认未取得。
- **本机 HTML 预览边界取证（2026-12-14，T473 续）**：HTML 确认按文本源码预览（不渲染、
  不内嵌浏览器），路径规范化＋工作区前缀校验、白名单、≤256 KiB、NUL／非 UTF-8 拒绝，
  新增 `html_previews_as_source_text_without_rendering`；`docs/browser-use/` 两份文档登记
  HTML 预览口径与 Chrome 扩展 backend 不排期（需设备浏览器 ADR）。回环 HTML 预览服务与扩展
  授权运行期未取得。
- **印尼语与土耳其语目录补齐（2026-12-14，T478 收口）**：id-ID、tr-TR 各 828 键并入
  `BUILTIN_LOCALES`（十六套），与英语同键同占位符；`normalize_locale` 增 `id* → id-ID`、
  `tr* → tr-TR`；`i18n-po` 语言清单同步到 16 并生成对应 PO。至此 T478／Check 550 判据全部
  取得：十六套同键、`pt-PT` 归 en、`id*` 归 id-ID、阿拉伯语与 RTL 不回退，i18n 17 项测试
  全绿、`i18n-po --check` 通过。
- **巴西葡萄牙语目录并入内建语言集（2026-12-14，T478 续）**：pt-BR 完整 828 键目录加入
  `BUILTIN_LOCALES`（十四套），与英语同键同占位符；`normalize_locale` 落葡萄牙语区域规则
  （`pt-BR` 命中、`pt-PT` 等归 en）；`i18n-po` 语言清单同步到 14 并生成 pt-BR.po；
  `docs/i18n/ui-locales.md` 登记语言集、归并表与未取得项。i18n 17 项测试全绿。
  id-ID、tr-TR 两套目录未取得（回退英语）。
- **顶部目录 Git 浮层与有界变更条目（2026-12-14，T465 续）**：`WorkspaceStatus` 增
  `entries`（`GitEntry`：路径、索引／工作树状态字符、冲突标记、重命名原路径；忽略项不入列，
  上限 4096 条超出显式拒绝）；GUI 工作区顶栏加“Git”按钮与浮层（≤12 条＋“另有 N 项”，
  非仓库与未取得显式空态），只读、不执行暂存／提交。6 键 ×13 套文案并同步 PO。
  app workspace 6、gui 118 通过。任务／项目二级顶栏与暂存／提交入口未取得。
- **主视图 48px 顶栏与安全区（2026-12-14，T479 续）**：`whcode-gui::main_window` 落 48px 顶栏
  常量、渲染表面三态（桌面渲染，Web／手机远控不渲染）、帮助按钮与内联窗控判定、按侧栏状态的
  左侧安全区（收起 120／展开 0）与分区几何（按钮区永不进入拖动区，窄窗口饱和不越界）；
  自动化与插件市场两个主视图共用该顶栏并替代工作区顶栏，帮助提示可展开复位；自动化复用
  只读任务快照，插件市场为显式空态。`whcode-platform` 新增平台窗控风格注入（GUI 不判断平台），
  窗控消息接 iced 窗口命令。4 键 ×13 套文案并同步 PO。main_window 5、platform 1、GUI 新增 2 项
  通过，gui 117 全绿，前端预算通过。无边框窗口与自绘窗控的实际启用、侧栏收起入口、插件市场
  数据源未取得。
- **远程项目注册表与导航状态存储边界（2026-12-13，T467 续）**：ADR-127 批准并落地
  `whcode-app::remote` 的项目／设备注册表裁决面——身份键＝通道＋主机指纹＋规范化路径
  （展示名不参与判等）、有界字段校验、幂等去重、稀疏顺序稳定、schema v1；五态连接状态保持
  内存运行态、不落库。装配根新增用户级 `remote-projects.json` 存储
  （`WHCODE_CONFIG_DIR` 可重定向；缺失＝空、损坏显式、≤64 KiB、原子写）与 CUI
  `remote projects` 只读列举（面 `remote.projects`，其余三端按 cli_local_admin 排除），
  2 键 ×13 套文案并同步 PO。app remote 8、bin 存储 3、cui 32、frontend_parity 10 通过。
  SSH／Server 通道接线、项目行 UI 与设置页设备管理未取得。
- **GUI 模型级选择与思考档位控件（2026-12-13，T469 续）**：`GuiLlmExecutor` 增
  `model_catalogue`（默认显式不支持）与 `run_with_progress` 的 `model`／`thinking_level`
  参数，装配根把两者透传 `TurnRequest`；GUI 对话面在剖面选择后增加模型选择（目录来自当前
  剖面）与按模型声明顺序的档位按钮组（“自动”＝不请求），换模型时未声明档位失效留空，
  换剖面清空模型与档位并重读目录；`whcode_app::llm` 再导出 `ThoughtLevel` 保持前端分层。
  2 键 ×13 套文案并同步 PO。gui 110（新增选择流 1 项）、app 483、llm 124、bin 198 全绿。
  Web 档位控件、非 OpenAI 兼容协议档位形状与 API Key 输入面未取得。
- **GUI 子代理模型三态编辑表单（2026-12-13，T470 续）**：`SubagentModelSource` 增
  `set_default`／`set_inherit_parent`／`set_explicit`（默认实现显式报“只读来源”），
  `SubagentModelStore` 以读—改—写（load→to_settings→变更→save）落盘；设置面板每行三按钮
  （默认／跟随主模型／指定模型），指定模型打开 provider／model／thought 三输入表单
  （保存／取消，指定态预填、空白档位按 None），GUI 先拒绝空标识、来源失败显式且表单保留。
  10＋1 键 ×13 套文案并同步 PO。gui 109（新增三态编辑写通来源 1 项）全绿。
  事件镜像、会话目录与运行态接线未取得。
- **GUI 子代理模型覆盖设置面板（2026-12-13，T470 续）**：GUI 注入 `SubagentModelSource`
  （装配根以同一 `SubagentModelStore` 实现），设置面板新增“子代理模型覆盖”节——刷新三态行
  （默认／跟随主模型／指定 provider/model@档位）、恢复默认（写入后回读，失败保留错误）、
  未接入显式；9 键 ×13 套文案并同步 PO。gui 108 全绿。事件镜像、会话目录与三态编辑表单未取得。
- **子代理模型覆盖持久化（2026-12-13，T470 续）**：`PersistedBuiltinModels`（schema v1）与裁决
  设置同源往返，版本／闭集／冲突／空值／超长显式拒绝；`SubagentModelStore` 存放于**用户级配置
  目录**（工作区之外，ADR-125 同类信任边界；`WHCODE_CONFIG_DIR` 可重定向），缺失＝全默认、
  损坏＝显式错误、写入原子（tmp＋rename）、读取 ≤64 KiB；CUI `subagent models [--reset]`
  列出三态并恢复默认（面 `subagent.models`），2 键 ×13 套文案。app 7、bin 5、前端对等 10
  全绿。事件镜像、会话目录与 GUI 三态控件未取得。
- **思考档位显式选择贯通（2026-12-12，T469 续）**：`LlmRequest.thinking_level` 经
  `TurnRequest`／`LlmRunRequest` 贯通到协议层；OpenAI 兼容请求体按“显式档位在声明内生效、
  失效留空不补、未请求取模型默认”求值（`apply_thinking_level_map` 升级）。CUI
  `llm run --thinking-level` 可用；`validate_thinking_level` 对未声明模型、未声明档位与越界
  取值显式报错（显式输入不静默丢弃）。Web 请求体接受 `thinking_level` 字段。app 15、llm 24
  （protocols）、bin 195 全绿。GUI/Web 滑杆控件与非 OpenAI 协议形状未取得。
- **思考档位选项地图 DSL（2026-12-12，T469 续）**：新增 `whcode-llm::http::option_map`
  ——对齐 ZCode 4.2.0 `model-option-map` 的受限 CEL 子集（字面量／`reasoningLevel` 变量／
  数组／对象／一元与算术／比较／逻辑／三元；无成员访问、无函数调用），把档位值求值为 JSON
  对象补丁；`ProfileModel.thinking_level_map` 在剖面加载期编译并对每个声明档位求值（非对象、
  语法错误、未声明档位却设地图均拒绝），`merge_into_body` 提供请求体合并；OpenAI 兼容请求体
  在模型声明默认档位时应用补丁（无地图／无默认／默认不在声明内不补丁）。llm 91 项全绿
  （新增 option_map 12 项、剖面校验 1 项、请求体应用 1 项）。显式档位选择与 turn 贯通、
  非 OpenAI 兼容协议未取得。
- **工作区顶栏状态行（2026-12-12，T465 部分）**：新增 `workspace::WorkspaceStatus`（路径、分支、
  已暂存／未暂存／未跟踪计数）与 `parse_porcelain_v2` 有界解析（≤20 000 行、单行 ≤4 096 字符、
  NUL 拒绝、分离头指针无分支）；装配根经受控子进程执行 `git status --porcelain=v2 --branch`，
  非 Git 工作区为显式空态；GUI 顶栏加状态行（显式刷新＋启动读取）与 6 键 ×13 套文案。
  app 4、gui 107、bin 195 项通过。顶部目录 Git 浮层、二级顶栏、暂存／提交入口未取得。
- **思考档位按模型声明与失效留空（2026-12-12，T469 部分）**：剖面模型可声明
  `thought_levels`（`{value,label}` 列表，顺序即选择顺序，≤16 条、取值 ≤32 字符、禁空白／
  控制字符、去重）与 `thought_level_default`（须为声明成员，未声明档位时不得设置）；目录视图与
  `GET /api/llm/models` 透传档位，新增 `llm::resolve_thought_level`——声明内生效、失效值留空
  不补（不回退默认）、未请求取已校验默认、未声明时任何取值都不生效；TUI/GUI 目录摘要在有默认
  档位时附 ` @<档位>`。llm 11、app 14、bin 5、web 1 项通过。GUI/Web 滑杆与 API Key 输入面未取得。
- **4.2.0 对齐增量：Gemini 思考签名与会话摘要 Todo 胶囊（2026-12-10，T468／T462 部分）**：
  `LlmToolCall.thought_signature`（可选，旧 JSON 缺字段反序列化为 `None`，`None` 不写出该键）
  随 `tool_calls_json` 落库；Gemini 请求侧在 `functionCall` part 原样回传签名，解码侧从 part
  读出（llm 76 项）。新增 `FrontendCommand::Todos`（`todo::current`：无快照为正确空、缺失会话
  `not_found`）与 `CommandOutcome::Todos`；GUI 摘要行顺序改为 Goal → Todo → Changes → Activity，
  Todo 胶囊展开有界详情（≤8 行＋“另有 N 项”，三态文案走目录，未知状态原样显示），8 键 ×13
  套文案并同步 PO（app 471、gui 102、domain 92 全绿）。
- **编辑重置文件与投影活动计数（2026-12-11，T463／T464 续、T461 续）**：编辑可选“同时重置文件”
  ——`apply_edit` 先按回退边界新到旧恢复被回退轮次的前像，再回退对话，文件恢复失败即中止不写回退
  事件（装配根 `CommandExecutor::edit_replace` 接入）；GUI 编辑状态条加默认关闭、发送后复位的开关。
  `completed_activity_count` 按轮次归并成功完成的工具调用，空轮保留上一批计数、失败与拒绝不计、不受
  预览条数限制（投影 schema 升 v3，前端 reducer 常量同步）。可编辑性收敛为
  `edit::can_edit_user_message` 单一裁决（最后一条用户消息且无进行中回合），GUI 删除本地规则。
  app 476、gui 104、web 101 全绿。会话分享改为 CUI 两段式二次确认：缺省只预检材料并回报降级摘要
  与确认令牌，带令牌才写盘，令牌与材料绑定、不符即拒绝无残留。cui 32、bin 196 通过。摘要活动
  批次收起边界补回归测试（提交即清空工具卡），gui 105。新增 CUI `session worktrees`：经 gitbash
  运行时执行固定的 `git worktree list --porcelain`，按受管根分类输出（主检出／受管／遗留／根外）
  与分支、锁定、可清理标记；面登记 `worktree.list`（CUI 只读，其余三端排除），无创建／删除与
  用户参数。app／cui／bin 与面契约全绿。续：新增 CUI `session worktree-remove`（T466）——经
  `plan_remove` 校验拒绝主检出／根外／锁定，缺省只预览、`--yes` 才执行；执行前拒绝不安全字符
  路径、`require(workspace.manage)` 能力、审计先行（新动作 `worktree_remove`，失败不执行），
  执行后重新列清单报告残留；面登记 `worktree.remove`（Destructive／PreviewConfirm／audited）。
  app worktree 5、cui 32、bin 195、前端对等 10 全绿。

- **后台 shell 任务：真实进程执行器与有界任务表（2026-12-08，T443／FR-814 第 2 阶段）**：
  `GitBashShellExecutor` 实现后台三方法：进程内有界任务表（在途上限 4、终态条目保留上限
  16、满额 `Backpressure`）、每任务 8 MiB 有界环形输出、8 KiB 尾读、1 小时总时长上限
  （查询／停止时惰性判定）、`Drop` 全量回收；与同步执行同一治理链（最小环境、凭据剥离、
  进程组、窗口抑制）。Windows 上 Git Bash 孙进程可能脱离 `taskkill /T`，读线程采用 2 s
  有界 join（超时分离，线程数有界且不常驻），已记入设计档案。真实进程测试：启动／增量
  输出／停止幂等／终态保持、满额 backpressure、未知 id `not_found`；whcode-bin 195 项全绿。
- **工作区配置统一信任与审计加固（2026-12-08，T480 第二轮／ADR-125／ADR-126）**：人工全量
  安全审计（不使用 CodeQL 等既有工具）发现 10 项并全部收口。新增
  `whcode_app::workspace_trust`：`profiles.json`／`.whcode/lsp.json`／
  `.whcode/webhooks.json`／`.whcode/shell.json` 四类仓库作者控制的配置，只有在用户配置目录
  `whcode-trust.json` 显式登记（内容 SHA-256 绑定）后才生效；CLI `whcode trust
  grant|revoke|status --kind <…>`。模型剖面：工作区回落未信任不加载，`CredentialRef::File`
  强制仓库外绝对路径（ADR-031 决策 6 落地）。LSP 装配按信任门禁注册；webhook 真实投递按
  信任门禁且 `token_env` 只允许 `WHCODE_WEBHOOK_` 前缀；shell 免审批白名单改由用户级
  `WHCODE_SHELL_ALLOWLIST`／`shell-allowlist.json` 提供，工作区文件只作 opt-in；SSH 会话
  主体改为公钥指纹（`ssh:SHA256:…`，用户名只进审计）；Hook 指纹纳入入口脚本内容 SHA-256；
  CSP `connect-src` 按实际监听来源展开（不再用 `ws:`／`wss:` scheme 源）；HTTP 解析拒绝
  `Transfer-Encoding` 与重复／非法 `Content-Length`；`runtime.install` 加 256 MiB 载荷上限；
  前像捕获／恢复补符号链接守卫。证据：ADR-125／ADR-126、`local/security-audit-2026-12-08.md`
  （本机报告，不入库）；新增 14 项测试。
- **yolo 权限模式（2026-12-08，G2／T442／FR-813／ADR-064 修订）**：会话级权限模式
  `ask`（默认）／`yolo` 落为 log-only 的 `PermissionModeChanged` 事件（可重放、分叉继承、
  可立即撤销），只允许用户切换（模型无切换工具）。`yolo` 下审批闸门把 `ask` 规则自动
  批准，仍成对落 `approval_asked`／`approval_decided` 审计（静态标记 `auto_yolo`），
  `deny` 规则与无应答者 fail-closed 语义不变。CUI 命令面
  `session permission-mode --session [--mode ask|yolo]`；七处生产闸门装配从会话状态读取。
  TUI 指示、GUI 设置与 Web 路由按矩阵登记为后续。store 3 单测、app 3 单测、
  approval 2 单测。
- **未跟踪物与 local 清理（2026-12-08，用户指令）**：`local/` 顶层非数据库文件 349 → 76
  （3.65 GB → 3.27 GB），删除 277 个一次性脚本／旧日志／API 转储／已合入 HEAD 的补丁与备份，
  以及 32 个旧实验与下载目录；保留数据库、凭据、`KEEP_ALWAYS`、源码克隆与工具链、被跟踪文件
  引用的证据与 12-06 起的近期件。21 条 `artifacts/clean-run-2026*.json` 按决定不入库并删除，
  `.gitignore` 同步移除放行规则；6 处指向已删本机探针的文档／ADR／spec 引用统一改为“一次性本机探针”
  口径。审计清单留档 `local/cleanup-audit-20261208.txt`（不入库）。
- **ZCode 4.2.0 对齐立项（2026-12-08，用户指令）**：`local/zcode-src` 由 `v4.0.0`
  （`a4b44451`）更新至 `4.2.0`（`82a618d4`，2026-12-07，无 tag）；新增任务书
  v6（TB-15—TB-20）、ADR-123（基线修订与增量立项）、FR-830—FR-849、T460—T479、
  Check 532—551；对齐矩阵、指南与研究清单同步刷新；门禁全绿（counts／traceability／
  coherence pre／knowing-first／docs-style／eol／i18n-po／adr-limits／whcode4_parity 4/4）。
  FR-842 首批落地：Hook 未绑定入口脚本提示（`script_entry`／`script_unbound`；CUI `hook list`
  与 GUI 设置只读节各显示一行说明与相对路径建议，不改 Admission、不新增按钮或 Trust 字段；
  文案 2 键 13 套并同步 PO；ADR-114 §7）。FR-845 落地：反馈清单支持
  `FeedbackModel`（reported／unreported＋原因），脱敏新增 token 计数键白名单
  （`is_token_count_key_name`；`refresh_tokens` 与未登记 `*_tokens` 仍脱敏）。FR-830 基线任务
  与 Check 532 本地取证勾选。FR-844 部分落地：分享包新增降级摘要（两类分组、文件类在前、
  全局最多 5 条、其余计 omitted、空组不生成），`ShareExport.degraded` 给出总数；`plan_session`
  预检令牌与 `export_session_confirmed` 二次确认（材料变化即拒绝且不写盘）；分享包不写会话标识；
  二次确认 UI 与撤销／删除确认未接。FR-841 部分落地：技能扫描改为分级诊断（根级失败一条且结果为空、
  条目级失败只跳过该条目、ENOENT／ENOTDIR 不记诊断、去重保序且 ≤32 条）；node-repl 面缺。
  FR-840 部分落地：`subagent_model` 三态互斥设置与裁决（Coding Plan 下 GLM-5.4／5.3 切
  GLM-5.3-Flash 并补最高档，Flash 缺失回退继承，显式覆盖缺模型／档位报错）；编排器补 `parked`
  标记（running 加字段、不改在途计数）与 `lost` 终态（父运行时登记表缺失即释放槽位）；持久化、
  事件镜像与 UI 未接。
  FR-831 部分落地：投影快照新增可缺席的 `latest_file_changes`（成功完成的 write_file／edit_file、
  按轮次开始序取最近、迟到旧轮不抢占、去重且 ≤32；schema v2 与前端常量同步）；其余三项字段缺。
  FR-833 部分落地：附件上限 8→10（ADR-112 §7）、附件分类与预览落点判定
  （`classify_attachment`／`preview_target`）与 `.ts` 系列 MIME 归一；选择 UI、PDF 页数分支与
  编辑态 rewind 未接。
  FR-835 部分落地：GUI Changes 浮层（Composer 行开关；Agent 文件区 ≤8 行＋总数、独立 Git 区
  ≤12 行、空态显式、只读既有快照；7 键 ×13 套文案）；顶部目录 Git 浮层与二级顶栏未接。
  FR-832 部分落地：GUI Activity 胶囊（运行／成功／失败分列，停止只在详情，详情 ≤8 行＋总数，
  只有停止项时隐藏；7 键 ×13 套文案）；摘要行扩为 Goal（含 Todo 计数）→ Changes → Activity
  有序胶囊，空类别不占位；Todo 独立胶囊与统一状态栏未接。
  FR-834 部分落地：GUI 历史 user 消息纯文本渲染并附复制按钮（剪贴板 Task），assistant／tool
  仍走 markdown；轮次 rail、`canEdit` 与编辑态未接。
  FR-836 部分落地：`whcode-app::worktree` 离线模型（porcelain 解析有界、受管根四类、创建计划只收单一普通分量、删除计划拒绝主检出／根外／锁定）；git 执行与设置页未接。
  FR-837 部分落地：`whcode-app::remote` 五态状态机（断连保留游标与位置、恢复计数耗尽转失败并给实际次数、手动重试重置、原因单行有界）；通道接线与设置页未接。
  FR-846 部分落地：`whcode-platform::file_association` 纯模型（24 个登记类型及六类分组、启动参数分类与附件上限 10 计数、最近聚焦主窗口选择）；系统注册、迁移向导与更新签名未接。
  FR-834 续：GUI 左侧轮次导航 rail（≥2 个 query 且宽度 ≥800px 才显示、低于阈值不预留占位、悬停山峰宽度 24／20.4／15px、点击按相对偏移滚动）；`canEdit` 与编辑态未接。
  FR-834 续：`whcode-app::edit::plan_edit` 编辑裁决（权限、会话、有效区、用户角色、前一 TurnFinished 边界或 0、草稿、有界扫描）；GUI 编辑流程已接线（最后一条用户消息可编辑、预填草稿、状态条可取消、提交先回退再重发、失败不发送；4 键 ×13 套文案）；`canEdit` 投影裁决与文件同时重置未接。
- **全量安全审计与加固（2026-12-08，T480／Check 552／ADR-124）**：十面审计后修复全部
  可行动项——依赖 `serde_json` 1.0.157（RUSTSEC-2026-0649／0650）、`curve25519-dalek`
  5.1.0（RUSTSEC-2026-0620）、`rustix` 1.1.6（RUSTSEC-2026-0486）、`arrow-*` 60.2.0
  （RUSTSEC-2026-0442）；工具路径新增符号链接逃逸与断链拒绝（`ensure_within_workspace`，
  覆盖内建文件工具、交付物登记与 LSP 查询）；Web 响应统一安全头（CSP／nosniff／
  X-Frame-Options／Referrer-Policy）；SSH 主机私钥与工作区数据库在 Unix 上收紧为 0600；
  TUI 绘制与 CUI 排版统一剥离终端控制序列（`strip_terminal_controls`）。`lru` 0.16.4
  复核为不可达（上游 `cryoglyph` 不调用 `pop`），`chrono`／`pin-utils`／`ttf-parser`
  的 unmaintained 标记跟踪上游。全量测试、clippy `-D warnings`、契约测试与 Code Scanning
  查询全绿；`cargo audit` 因 GitHub 不可达，依赖查询以 OSV API 完成。
- **打包器迁移 Rust（2026-12-07，G5／T457／FR-828／ADR-107）**：`package-windows.py` 迁为
  `whcode-xtask package-windows`（白名单打包、`SOURCE_DATE_EPOCH` 驱动的确定性 zip、
  内置 ZIP 读取器的仓库外安装验证、记录落盘；参数 `--target`／`--out`／`--verify`／
  `--record` 同名同义），`build-release.yml` 打包步切换后删除脚本；`PYTHON_ALLOWLIST`
  6→5，`toolchain-no-python` 登记 2→1。同 `SOURCE_DATE_EPOCH` 两次打包字节一致；真实
  安装验证三条命令退出 0（记录 `artifacts/install-verify-windows-amd64.txt`），
  `check-release --write` 四方一致。迁移中修三处缺陷：DOS 1980 起点常量、路径校验返回
  相对路径、zip 条目展平（ADR-047 修订记录）。
- **GUI 全局字号缩放（2026-12-06，G3／T445／FR-816）**：字号设置 80—160 从“仅面板
  预览”改为全局生效——`rich_line`／`colored_line`／`md_elements` 三个文本汇聚点统一按
  进程级百分比换算，标题、正文、面板、工具卡与 side pane 一并缩放；比例用 `AtomicU32`
  保存（与既有进程级静态同模式），字号步进／复位与启动恢复同步写入。gui 86/86
  （新增换算与消息同步用例）；`font_sizes_come_only_from_spec_scale` 保持通过。
- **Goal 验证触发工具（2026-12-06，G4 批 2／T447／FR-818／ADR-122）**：`verify_goal`
  工具（无参，模型只触发、不撰写命令）随 shell 治理一并注册（无 shell 则不暴露）；`whcode-app::turn`
  的 `handle_verify_goal` 拦截分支：每 turn 至多一次、需 shell 治理与工作区，调
  `goal_verification::run_verification` 落 `GoalVerification*` 事件并回填 role:tool 与工具卡
  事件，失败结构化、不中断父 turn。turn 级用例取证（模型触发→验证→回填通过＋事件落库）。
  证据：tools 59、app 416、clippy／layering 全绿。
- **对齐执行 G1—G5 收口（2026-12-07，G2—G5／T442—T459／Check 531）**：G2 收口（T442／T443 勾选）、
  G3 收口（T445／T446 勾选，配额面板无数据源、插件市场不排期、mermaid 不引渲染库等登记缺口）、
  G4 主体收口（T447—T455 勾选；T448 事件镜像／UI 徽标、T449 异步 Hook／软链、T450 资源测量
  登记缺口）、G5 完成复核／迁移主体／CI 与 Code Scanning 回填／账本与矩阵对账。T459 勾选、
  Check 531 转 `outcome-supported`；003 任务书状态改“已完成”。全量门禁：`fmt`／clippy
  `-D warnings`／`cargo test --workspace`（79 套件、1906 passed、0 failed）／docs-style／eol／
  i18n-po／counts／traceability／coherence end --strict（0 未登记反例）全绿；CI run 47749739257
  （`c20ccb6`）platform-verification success、codeql success；`xtask code-scanning` 0 条 open。
- **子代理工具暴露修正（2026-12-07，G4／T448／FR-819／ADR-111）**：ADR-111 的 2026-12-06 条目
  声称“模型经工具触发 spawn 已为真实链路”，但 `spawn_subagent` 未进入任何注册表，模型实际不可见。
  新增 `whcode-tools::SpawnSubagent` 描述符与 `registry_with_turn_tools(..., subagents)` 开关：
  仅 serve 装配置 `true`（`ServeLlm::with_subagents`），Web 同步 turn／CUI／GUI／TUI 保持 false，
  Web 在 `handle_request_with_llm` 内显式降为 false（其 turn 不经 serve 派发）。tools 62 全绿。
- **Goal 验证命令面（2026-12-07，G4 批 2 续／T447／FR-818／ADR-122）**：`/goal <目标> --verify "<命令>"`
  与 `/goal verify "<命令>"`／`/goal verify`（立即跑一次）解析落地（引号剥离、空命令与超限显式拒绝）；
  门面增 `GoalSet { verify }`／`GoalVerifySet`；CUI `session goal --verify-command`／`--verify`、Web
  `POST /api/goal` 的 `verify` 字段与 `action: verify-command|verify`（需 shell 治理与工作区，缺则显式
  拒绝）、GUI `/goal verify` 经 `CommandExecutor::verify_goal` 落库回显；TUI 目标摘要追加验证徽标
  （13 套 `tui.goal.verify_*`）。测试：app 417、web 99、bin 191、cui 32、domain 90 全绿。
- **GUI 工具卡内联 diff（2026-12-06，G3／T446／FR-817）**：工具输出中的 unified diff
  由 `tool_diff_lines` 识别（`+++` 文件头与 `@@` 块头同时出现才判定），默认折叠长上下文
  可展开／折叠（`Message::ToolDiffToggle`，turn 运行期也穿透冻结门）；渲染复用
  `whcode-app::diff_fold` 的折叠与二次脱敏口径，120 行有界上限；非 diff 输出保持纯文本。
  gui 86/86。矩阵“内联 diff 与 patch”描述同步。
- **会话生命周期 Hook 补齐 CUI 接线（2026-12-06，T449 续／FR-820／ADR-120 §7）**：
  先前条目声称 CUI 已接线，但代码当时未落入 `cui_dispatch.rs`（登记值先于实现）。本次补齐
  `SessionCommand::New`／`Archive`（`archived=true`）成功后的 `dispatch_session_lifecycle`
  调用与 2 条 CUI 用例（创建→start、归档→end、取消归档不触发），bin 全量 190 用例通过。
- **窗格内会话切换（2026-12-06，G2-05／T443／FR-814）**：GUI 多窗格标题栏新增原生
  `pick_list` 会话选择器，直接改目标窗格绑定而不移动焦点；焦点窗格切换沿用草稿
  保存／恢复与主选区同步，非焦点窗格只换绑定并刷新有界预览；越界窗格号与未知会话
  显式忽略，切换成功持久化布局。文案 `gui.pane.select` 入 13 套目录并同步 PO；
  gui 85/85（新增 1 条）。矩阵“三栏工作区／多会话分屏”描述同步修正。
- **Web 对话正文 markdown 最小集（2026-12-06，T446／FR-817）**：新增零依赖
  `markdown.js`（与 GUI `md_project` 同规则：标题、无序列表、代码围栏、行内码），
  assistant 正文经其渲染；节点只用 `textContent` 构造，不拼 HTML，模型正文按不可信
  数据处理。资产路由与预算清单加入 `/markdown.js`；web 99/99、前端预算通过、
  bun 冒烟 9/9（`artifacts/t446-markdown-bun-smoke.txt`）。mermaid 与工具卡内联 diff
  仍登记为缺口。

- **pr-bench-gate 与 measure-nfr-budgets 部分迁移（2026-12-06，B4／T457／FR-828）**：
  `benchmarks/pr-bench-gate.py` 迁为 `whcode-xtask pr-bench-gate`——runner 类别**逐字复刻**
  CPython `platform.platform()` 的 Windows 分支（CIM `Version`／`ProductType`／
  `ServicePackMajorVersion`，客户端／服务器发行名同表、取不超过当前版本的最大键），
  本机 Python 3.15.2 实测 `Windows-11-10.0.26300-SP0` 与 Rust 输出逐字一致；`--self-test`
  六探针（抖动放行／回归拦截／缺指标拒绝／绝对兜底／分位数解析／跨轮中位）等价；
  `platform-verification.yml` 的 PR 门禁步与 perf-budget 基线步改走 Rust，脚本删除
  （`PYTHON_ALLOWLIST` 7→6）。`benchmarks/measure-nfr-budgets.py` **部分迁移**为
  `whcode-xtask measure-nfr-budgets`（`bench-measure` 特性）：nfr201/202（serve 空载与
  10 万事件活跃 RSS）迁 Rust，同夹具两版判定一致（NFR-201 均临界 FAIL 35.07／36.18 MB、
  NFR-202 均 PASS 40.62／41.99 MB）；nfr205/206（pywin32 控制台驱动）按
  `rust-toolchain-policy.md` §5 登记局部缺口，脚本保留、desktop job 仍调 Python；
  `platform-verification.yml` 的 nfr201/202 步改走 Rust。合并语义按条目 `nfr` 字段去重
  （修复旧 Python 条目与 Rust 条目并存的缺陷）。证据：
  `artifacts/pr-bench-gate-migration-2026-12-06.md`、
  `artifacts/measure-nfr-budgets-migration-2026-12-06.md`。
- **measure-memory-pressure 迁 Rust（2026-12-06，B4／T457／FR-828）**：
  `benchmarks/measure-memory-pressure.py` 迁为 `whcode-xtask measure-memory-pressure`
  （`bench-measure` 特性）：并发读者（serve 回环明文＋4 线程 × 30 轮 × 3 端点）与写入
  压力（`bench baseline`）两场景，std `TcpStream` 发 HTTP、`sysinfo` 50 ms 采样 RSS；
  保留“只记录不判定”（`verdict=recorded`／`budget_mb=null`）与零样本判未取得信号。
  默认规模同机对照：两场景键集与 Python 版完全相同，RSS 中位 46.11／46.31 MB（读者）与
  48.89／49.50 MB（写入）；`platform-verification.yml` perf-budget 步骤改走 Rust，
  `PYTHON_ALLOWLIST` 8→7。证据：`artifacts/measure-memory-pressure-parity-2026-12-06.md`。
- **run-baseline 迁 Rust（2026-12-06，B4／T457／FR-828）**：`benchmarks/run-baseline.py` 迁为
  `whcode-xtask run-baseline`（`bench-measure` 特性）：`sysinfo` 取 CPU／内存、PowerShell
  CIM 取 OS、`rustc -vV` 取工具链，补齐 `measurement_discipline` 全字段（OS／CPU／内存／
  工具链／编译类型／脚本路径／UTC／命令行／cargo 路径／平台分离说明），保留夹具自报生成
  时间并在自报构建类型不一致时写说明；取不到的字段写 `<未取得证据：…>`。`cargo check`／
  `clippy -D warnings` 通过、xtask 单测 123/123。**live 对跑（2026-12-06 补）**：新增诊断
  参数 `--bench-exe`，以 Python 版编排所建的同一 release 产物运行——顶层与
  `measurement_discipline` 键集完全一致、`schema_version`／`duckdb_engine_version`
  相同、`runs` 3 次与 `db_bytes` 相同；默认 `cargo run --release` 路径仍受本机安全软件
  锁（`os error 5`）与并行会话在途编译错误阻塞，如实登记（`--bench-exe` 仅诊断用）；
  脚本删除。
  证据：`artifacts/run-baseline-migration-2026-12-06.md`。
- **smoke-sensenova 迁 Rust（2026-12-05，B4／T457／FR-828）**：`smoke-sensenova.py` 迁为
  `whcode-xtask smoke-sensenova`——TLS 与系统根证书交给系统 `curl`（ADR-118 路线 B），
  API key 只经临时 `-K` 配置传入、不进 argv 与日志；无凭据判 `skip` 并明示“不是通过”，
  同凭据实跑两版均 PASS、记录仅时序差；首版 payload 的 `model` 漏引号致 HTTP 400 已修复。
  `PYTHON_ALLOWLIST` 10→9；`requirements-dev.txt` 保留（Pillow／fonttools／pywin32 仍被
  `gui-probe`／`subset-fonts`／`measure-nfr-budgets` 需要），`package-windows`／
  `make-brand-assets`／`subset-fonts` 按 §5 登记为缺口。证据：
  `artifacts/smoke-sensenova-parity-2026-12-05.md`。
- **子代理真实后台 turn 派发（2026-12-05，T448 续／FR-819／ADR-111 §2.3 修订）**：用户选定
  “子会话策略”——子代理后台 turn 写独立子会话 `subagent:<parent>:<id>`（复用 ADR-119 自动化
  turn-worker：turn-worker＋`Arc<Mutex<Connection>>` 连接锁，单写者保持），父 turn 在 join 据完成
  结果落 orchestrator 终态。落地 `ensure_subagent_session`／`dispatch_subagent_turn`／
  `subagent_result_from_outcome`（`RunOutcome`→`SubagentResult`，结构化失败不吞错），e2e
  `subagent_turn_dispatches_in_subsession_and_completes`（stub LLM 完成整轮→槽位归还→`complete`→
  `join` 取终态→子会话承载 turn 事件）。ADR-111 §2.3 追加修订（§2.3 原文两种落表实现：(a) 同会话
  镜像需 `run_turn` 事件汇抽象（不可逆 seq 面）；(b) 子会话（本切片择），不改核心 turn 循环）。
  派发原语标记 `#[allow(dead_code)]`（待 serve-loop 驱动与父 turn 工具触发 `spawn` 接入）。
  证据：bin 187（含子代理 e2e 1 用例），clippy `-D warnings`／layering 全绿。
- **Mimosa 封印扫描与前端同源守卫（2026-12-05，G5）**：对 `1f9d85f` 净树（`git archive` 导出，覆盖
  complete、319 文件）运行 Mimosa `security-scan run` 并封印；28 条发现逐类判定——10 条 high 全为
  测试夹具凭据与浏览器 `fetch` 误报（探针与依据见报告），18 条 medium 属本机 CLI／工作区配置的路径与
  命令执行面，不接收远端输入；`fetchJson`／`postJson` 新增同源相对路径守卫，避免携带 Bearer 令牌的
  请求发往外部主机。报告：`docs/analysis/2026-12-05-mimosa-sealed-scan.md`（seal `sha256:af606d5e…`）。
- **安全门收口：CodeQL 12 条清零与门禁红修复（2026-12-05，G5／T457）**：
  `cui_dispatch.rs` 的 Hook 清单不再把“是否信任”命名为 `trusted` 词根（CodeQL 敏感命名启发式
  会把它当凭据派生值，污染 `execute` 返回值并波及全部输出与断言水槽，12 条
  `rust/cleartext-logging` 均由此产生）；`child::run` 改为先接管管道再等待退出，并加
  “大输出不死锁”回归用例——2026-12-04 `codeql.yml` 的 `analyze-rust` 红即 `tar -tf` 列表塞满
  管道、旧实现先等退出后读流而死等 600 s；`feature-parity.md` 补 `hook.run` 行，四端对等门禁
  恢复 90/90。SonarCloud main 复核：Quality Gate passed、0 条未解决 issue。
- **measure-resources 迁 Rust（2026-12-05，B4／T457／FR-828／ADR-121）**：
  `.github/scripts/benchmarks/measure-resources.py` 迁为 `whcode-xtask measure-resources`，
  新增可选依赖 `sysinfo`（仅特性 `bench-measure`，默认依赖图不变），保留 50 ms 轮询与
  “零样本判未取得信号”判定；同夹具 `session_switch` 两版均 PASS、报告键集与判定一致
  （峰值 RSS 94.9／99.4 MB、CPU 47.27／47.83 s，口径差异已登记）。
  `platform-verification.yml` 测量步骤改走 Rust，`PYTHON_ALLOWLIST` 11→10。证据：
  `artifacts/measure-resources-parity-2026-12-05.md`。
- **Hook 真实子进程执行器（2026-12-05，T449 续／FR-820／ADR-114／ADR-120）**：ADR-120 已批准并实现——
  `whcode_app::hooks::run_hook_subprocess` 把 `run_ready` 的注入执行器落地为受限子进程（工作区 cwd、
  `env_clear`＋白名单剔除密钥、超时轮询 `try_wait` 超时即 kill、v1 输出到 null、非零退出/超时＝Err），
  `run_hooks_for_event` 编排（加载→恢复信任→`run_ready` 只跑已信任且匹配），每次执行写审计
  （`PermissionChange`／`hook:<id>`／`change=ok|fail|timeout`，不记命令/输出正文）；平台 shell 选择经
  `whcode_platform::process::shell_command`（cfg 集中 platform，过分层门禁）。执行入口 CUI
  `whcode hook run <event> [--tool]`（surface `hook.run`）。证据：app 409（含执行器 2 用例）、bin 182
  （含 `hook run` 1 用例，未信任不执行/未知事件拒绝/信任后执行）、cui 32、platform 31、layering/layout、
  docs-style 全绿。**`pre_tool`/`post_tool` 自动分派**已接入 `turn.rs::run_turn_inner`（工具调用前后；
  有界、失败不中断 turn、无配置即空操作），turn 级用例 `trusted_pre_and_post_tool_hooks_run_and_audit`
  验证已信任 pre/post_tool 在工具调用前后运行并写执行审计（app 410）。
- **Hook 会话生命周期自动分派（2026-12-05，T449 续／FR-820／ADR-120 §7）**：`session_start`/
  `session_end` 自动分派落地——新增 `whcode_app::hooks::dispatch_session_lifecycle`（失败隔离、无返回
  `Result`、不中断/回滚会话创建/归档、无配置即空操作）。触发点＝会话创建/归档路由：Web
  `whcode-web`（`/api/sessions/new`→`session_start`、`/api/sessions/archive` `archived=true`→
  `session_end`，取消归档不触发）与 CUI `cui_dispatch`（`SessionCommand::New`／`Archive`）经同一应用
  门面 `execute_command(SessionNew|SessionArchive)`，在调用点成功后调用本助手。“每会话一次”由“路由是
  创建/归档唯一入口、命中一次即一次”天然满足，无需幂等标记；`workspace_root` 由装配根在各调用点注入
  （Web 经 `handle_request_with_llm` 参数、CUI 经 `open_db(workspace,…)`），`None` 即跳过。**GUI／TUI**：
  GUI（iced）与 TUI 的会话创建/归档经装配根注入的 `TuiCommandExecutor::execute`（持连接与 workspace），
  实际执行成功后（`CommandOutcome::Session`，非预览）同样调用本助手，四前端齐备。Reactor/调用线程占用
  有界（≤15 s 超时、离散低频、触库回 503 与 turn 同口径），异步 io_gate worker 派发登记为复用项。
  证据：app 411（含失败隔离 1 用例）、web 98、bin 190（含 CUI 2 于 2026-12-06 补齐、serve Web 路由
  1、store_source GUI/TUI 1 用例，审计以 `id LIKE 'A-hook-run-%'` 与信任审计区分）、layering/layout、
  docs-style、adr-limits、counts、eol 全绿。登记缺口：异步派发（不占调用线程/Reactor，多客户端
  Reactor 响应度或 GUI UI 流畅度不达标时启用 io_gate worker）。

- **G5-02／G5-06 收口（2026-12-05，T457／FR-828）**：七个已迁 Rust 的 Python 脚本
  （`check-actions`、`check-code-scanning`、`check-release`、`check-workflows`、`tui-smoke`、
  `web-smoke`、`analyze-nfr204`）完成 CI 与文档收口并删除：`platform-verification.yml`
  三处语义门禁与 action 门禁、`codeql.yml` 两处门禁（移到工具链就绪后、仅 rust job）、
  `package-freebsd.sh` 的 TUI／Web 冒烟均改走 `cargo run … whcode-xtask`；`PYTHON_ALLOWLIST`
  19→12，`codeql.yml` 移出 `toolchain-no-python` 迁移缺口登记。同批完成 G5-06：源码与注释
  零上游产品名字面量（`crates/**/*.rs`、`tests/**/*.rs`），新增 `source_no_legacy_brand`
  契约（含植入样本与行级豁免理由校验），两个契约测试文件与目标更名为 `test_whcode4_*`／
  `whcode4_*`。证据：`artifacts/source-no-legacy-brand-2026-12-05.md`。
- **自动化 serve 循环端到端收口（2026-12-05，T450 续／ADR-119）**：抽出 `run_automation_tick`（循环仅在
  60s 节流处调用它），新增确定性端到端单测 `automation_tick_dispatches_turn_end_to_end_with_stub_llm`
  （stub LLM）——闭合 认领→幂等建会话→派发后台 turn→stub 完成整轮→槽位归还→`Succeeded`→`complete_due`
  →attempts 0 的完整派发信号链（收口上一批登记的端到端缺口）。bin 180→181，既有无回归。登记缺口仅余
  同夹具资源测量（NFR-216，perf 通道待回填）。

- **自动化 serve 循环接线（2026-12-05，T450 续／FR-821／ADR-117／ADR-119）**：把定时任务调度状态机
  接进 `Command::Serve`——到期任务在真实 serve 中触发并投递提示 turn。app 契约拆 `claim_due`（按可用
  turn 槽位认领并推进 `last_slot`、认领即消费）／`complete_due`（异步按结果落库：成功清零、失败累计
  达上限停用），`run_due` 委托两段；`serve_loop` 内 60s 节流的 Reactor timer 事件，仅在连接空闲且
  `active_turns < MAX_ACTIVE_TUNS` 时按可用槽位认领；`dispatch_automation_turn` 复用 turn-worker 形态
  但无 HTTP 回复、共用 `MAX_ACTIVE_TURNS` 上界（SlotGuard Drop 释放、spawn 失败回退），turn 写事件经
  `poll_events` 广播，完成经 mpsc 回送 `RunOutcome`、循环空闲时 `complete_due` 落库，panic/断开按
  `Failed` 收敛（不假成功）；`ensure_automation_session` 派生 `automation:<task_id>` 找或建、不重复建。
  证据：clippy（app/bin）零告警、`cargo test -p whcode-app automation` 13、`-p whcode-bin` 180（含
  `ensure_automation_session` 幂等、既有无回归）、workspace check／layering 全绿。登记缺口：后台 turn
  经完整循环端到端（stub LLM）未直接 E2E、同夹具资源测量（NFR-216）属 perf 通道待回填。

- **工具链去 Python：EOL 门禁收口（2026-12-05，G5-02／T457／FR-828）**：
  `check-eol.py` 的 Rust 等价版 `whcode-xtask -- eol` 早已迁且 CI 步骤已走 Rust，本批补收口——
  移出 `PYTHON_ALLOWLIST`、删除脚本、改 CONTRIBUTING.md 命令。跟踪脚本 20→19。
  `python-inventory` 19/19、`toolchain-no-python` 无未登记执行、`workflows` 通过、实跑 CRLF 0／BOM 0。
  证据：`artifacts/rust-toolchain-eol-cutover-2026-12-05.md`。
- **工具链去 Python：覆盖率门禁 CI 收口（2026-12-05，G5-02／T457／FR-828）**：
  `check-coverage.py` 的 Rust 等价版 2026-12-01 已迁（`whcode-xtask coverage`），本批补 CI
  收口——`platform-verification.yml` 的覆盖率步骤解释器由 Python 换成
  `cargo run … whcode-xtask coverage`、移出 `PYTHON_ALLOWLIST`、删除脚本；判定口径不变
  （crate 级行覆盖、阈值 90.0%，实跑 app 90.15%／store 89.30%，`coverage-pilot` 仍为非阻断
  schedule job）。`python-inventory` 台账 20/20 一致、`toolchain-no-python` 无未登记执行、
  `workflows` 语义门禁通过。跟踪脚本由 21 降至 20；AGENTS.md §3 命令改走 Rust。
  证据：`artifacts/rust-toolchain-coverage-ci-cutover-2026-12-05.md`。
- **GUI Hook 信任审批（2026-12-05，T449 续／FR-820／ADR-114）**：设置面板 Hook 节在只读
  列表上，每行按信任态给“信任/撤销”按钮——待审批行给“信任”、已信任行给“撤销”；动作经
  `HooksSource::trust_hook`／`revoke_hook`（能力 `hook.trust.write`）由装配根
  `WorkspaceHooksSource` 调 `whcode_app::hooks::trust_persisted`／`revoke_persisted` 落库
  （`hook_trust`，schema v25）并审计（`permission_change`／`hook:<id>`，不记命令正文），
  成功后重拉由真实持久态驱动展示、不在本地伪造；只读来源默认“不支持”。i18n 3 键×13＋PO，
  hook 节 hint 改为“即时持久化并审计”。证据：clippy（gui/bin）零告警、
  gui 84（含 `hook_trust_and_revoke`）、bin `hooks_source` 2、domain i18n 对等 17；
  Check 521 保持 `[exercised]`（真实子进程执行器、软链导入、ZCode 配置兼容仍为缺口）。

- **工具链 Rust 化：clean／record-deps 迁移（2026-12-05，G5-02／T457／FR-828／ADR-107）**：
  `clean.py` 迁为 `whcode-xtask clean`（B3），`platform-matrix/record_deps.py` 迁为
  `whcode-xtask record-deps`（B5），两脚本删除；`build-release.yml`／`platform-verification.yml`
  的清理与依赖记录步骤改走 Rust；`build-release.yml`／`platform-verification.yml`／`codeql.yml`
  仍因 `package-windows.py`／`check-workflows.py` 等保留 `toolchain-no-python` 登记（3 个工作流，
  本批维持）。等价性：同输入 `--scope stray`／
  `--scope all` 的 dry-run 两版 stdout 逐行一致（仅 Windows 上 Python 输出 CRLF）、退出码 0，
  `--record` 证据 JSON 去除运行期 `date` 字段后逐字节一致；同一 CI 作业环境（含
  `DUCKDB_LIB_DIR`）下 `deps-windows.txt` 去除 `generated_at_utc` 时间戳后逐字节一致、退出码 0。
  迁移中修复 `record-deps` 两处真实缺陷（`find_duckdb` 载荷偏好键误用 gnullvm 编译目标，应改用
  宿主架构 MSVC 三元组；`merge_block` 逐行过滤丢弃 `cargo tree` 内部空行）与 `clean.rs` 的
  `render_record` `items.len()` 类型与一处 `\u` 转义。证据：`cargo test -p whcode-dev`
  xtask 二进制 100＋clean_module 18＋record_deps_module 24 全绿、`clippy -D warnings` 零告警、
  rustfmt 通过、`python-inventory` 21/21 一致、`toolchain-no-python` 与 `workflows` 门禁通过；
  Check 529 保持 `missing`（CI 仍安装 Python、其余脚本未迁）。

- **工具链 Rust 化：setup-windows-llvm 迁移（2026-12-05，G5-02／T457／FR-828／ADR-107／ADR-118）**：
  `setup-windows-llvm.py` 迁为 `whcode-xtask setup-windows-llvm`（路线 B：`curl` 下载＋Windows 系统
  `tar`（bsdtar）两段式解包，Rust 自持 SHA256／字节双因子校验与 §1.4 路径穿越成员校验，零新依赖，
  与 `fetch-duckdb` 同构），脚本删除；`codeql.yml`（1）、`platform-verification.yml`（8）、
  `build-release.yml`（2）共 11 处调用改走 Rust（ARM64 形态追加 `--rustup-toolchain`／
  `--rustup-target`），`toolchain-no-python` 的理由随登记收缩。ADR-118 立（背景／决策／后果／替代／
  失效条件／批准记录：用户 2026-12-05 批准路线 B 与本批实施）。等价性：`--selftest` 通过；
  `--print-env` 与 Python 版 LF 归一后逐字节一致（仅换行差异）；常量与哈希逐字搬移。证据：
  `cargo test -p whcode-dev` setup_windows_llvm_module 18 全绿、`clippy -D warnings` 零告警、
  `rustfmt` 通过、`toolchain-no-python` 与 `workflows` 门禁通过；Check 529 保持 `missing`（CI 仍
  安装 Python、其余脚本未迁）。

- **工具链 Rust 化收口（2026-12-05，G5-02／T457／FR-828／ADR-107）**：`coherence` 门禁迁入
  `whcode-xtask coherence`（27 个 direct 谓词、9 个 delegate 映射、16 个 registered；
  pre／mid `--independent`／end `--strict`／`--selftest`／`--ledger-check` 五模式 stdout 与
  Python 同刻逐行一致、退出码相同，报告 JSON 去除 `generated_at` 后 53 条结果零差异）；
  `cross-check` 迁入 `whcode-xtask cross-check`（BSD 目标 skipped 条目与 JSON 结构一致，
  13 项测试通过）。同批删除 10 个已迁移脚本（`coherence.py`、`doc_counts.py`、
  `traceability.py`、`check_counts.py`、`check-knowing-first.py`、`check-adr-limits.py`、
  `check-docs-style.py`、`check-standards-baseline.py`、`i18n-po.py`、
  `platform-matrix/cross-check.py`），`PYTHON_ALLOWLIST` 由 34 降至 24，
  `toolchain-no-python` 仍为 3 个工作流登记并通过；`AGENTS.md` 与
  `docs/guides/rust-toolchain-policy.md` 的命令示例与未迁余量同步（15 个）。证据：
  `cargo test -p whcode-dev` 92＋13 全绿、`clippy -D warnings` 零告警、四个改动文件 rustfmt
  通过；Check 529 保持 `missing`（CI 未全切、仍安装 Python）。

- **Hook 设置面（2026-12-04，G4／T445 续／FR-816）**：GUI 设置面板新增只读“Hook”节——经 `HooksSource`
  只读来源 trait 展示 `id · event · 已信任/待审批`（≤16 行，`MAX_HOOK_ROWS` 与 `hooks::MAX_HOOKS`
  同值），`hook_status_rows` 复用 `hooks::ready` 判信任态、不另立逻辑；不执行 Hook、不注入正文、
  无信任/撤销按钮（变更仍属 T449 CUI 面）；空目录给 `.whcode/hooks.json` 放置提示、未接入/失败显式。
  `run_with_hooks` 提供数据通路（原 `run` 委托 `None`，bin 无需改动）。8 键 ×13 套并同步 PO。
  证据：clippy -D warnings（gui）零告警；gui 82 全绿（含 `hooks_section_lists_trust_state_and_
  placement_hint`）、domain i18n 对等通过。注：修正了实现中两处键名（`hooks_failed`→`hooks.failed`、
  `hooks_no_source`→`hooks.no_source`）使错误/未接入文案可正确解析。**装配根接线（2026-12-04，G4 续）**：`whcode-bin/src/hooks_source.rs`
  （`WorkspaceHooksSource` 实现 `whcode_gui::HooksSource`）复用共享 `Arc<Mutex<Connection>>`、`load_
  workspace_hooks`＋`apply_persisted_trust`（能力 `hook.trust.read`）恢复持久信任，`gui_command`
  改调 `run_with_hooks`，库打开失败注入 `None`（仍显未接入）。生产 GUI 从“未接入”变为真实信任态
  （信号链闭合）；bin 177、gui 82 全绿。**登记缺口**：全局字号渲染缩放、插件市场面、供应商能力徽标、
  配额面板；T445 不勾，Check 517 保持 `missing`。

- **字号设置（2026-12-04，G4／T445 续／FR-816）**：`UiPreferences` 增 `font_scale`（百分比，
  默认 100，范围 80—160，步进 10）；`ui_settings.rs` 加载缺省按 100、越界／非整数显式拒绝（不静默
  夹紧）、保存先校验再落盘（版本 1／16 KiB／原子替换，往返保真）。GUI 外观节加字号减／增／恢复
  默认原生控件与百分比预览，改动即时落盘并在 `run()` 启动读回偏好实现重启恢复；新增
  `gui.settings.font_scale.*` 5 键入 13 套目录并同步 PO。**部分应用**：当前仅设置面板字号预览
  随比例缩放，全局跨视图树字号缩放需逐处传入比例，登记为另行推进项，未伪造全局生效。证据：clippy
  -D warnings（gui／bin）零告警；gui font_scale 2 条、bin ui_settings 3 条、domain i18n 对等
  （`all_catalogs_define_the_same_keys`／`po_catalogs_match_properties`）通过。注：i18n-po --check
  未能复跑（工作树含并行在途的 whcode-dev/xtask/coherence.rs，致 whcode-dev 暂不可编译，非本改动
  所致；domain 等价测试作为替代证据）。**登记缺口**：全局字号渲染缩放、插件／Hook 设置面、供应商
  能力徽标、配额面板；T445 不勾，Check 517 保持 `missing`。

- **定时任务只读 CUI/Web 视图（2026-12-04，G4／T450 续／FR-821）**：CUI 新增 `whcode automation
  list`、Web 新增 `GET /api/automation`——均经 `whcode_app::automation::load` 纯读工作区库，列出
  任务 id／启用位／间隔／空闲门控／重试上限／`last_slot`／`attempts`／`has_prompt`；surface 登记
  `automation.list`（复用既有 `session.read` 能力；CUI 与 Web 均 Implemented，不新增能力）。调度器
  仍只由调用方显式 `tick` 驱动，两命令纯读不写。空工作区返回 `count:0`（正确的空）。bin 与 web
  各 1 条用例覆盖空库与单任务字段保真。**GUI 消费端**：设置面板新增只读“自动化任务”节——
  `AutomationSource` ＋`WorkspaceAutomationSource`（复用共享 `Arc<Mutex<Connection>>`、`automation::load`
  纯读）经 `run_with_automation` 注入装配根，列出任务 id／启用位／间隔／空闲门控／重试上限／
  `has_prompt`（不含 prompt 正文），≤16 行、空目录与未接入显式；`gui.settings.automation.*` 13 键
  ×13 并同步 PO。证据：clippy -D warnings（gui/bin）零告警；gui 83（含 automation_section 用例）、
  bin automation 3、domain i18n 对等通过；i18n-po --check、docs-style 全绿。**登记缺口（不排期）**：
  周期驱动调用方（`Command::Serve` 未接线）、重复投递建会话去重端到端、提示 turn 实际投递；
  T450 不勾，Check 522 保持 `[exercised]`。

- **diff 折叠下沉 app 并由 Web 复用（2026-12-04，G4／T446 续／FR-817）**：把 GUI 内的纯折叠
  逻辑（`DIFF_CONTEXT_KEEP`／`DiffRenderRow`／`redact_diff_text`／`fold_diff_lines`）下沉到
  `whcode_app::diff_fold`，GUI 与 Web 共用同一实现（消除重复口径）；`GET /api/diff` 增
  `expanded` 参数（缺省折叠）并返回 `folded` 渲染行（折叠计数行／实行），Web `app.js` 据此
  渲染折叠计数行（复用 `gui.diff.folded` 词条）。app diff_fold 3 条、web 路由断言、gui diff
  3 条全绿；前端预算（JS 11952 B / CSS 6087 B）与 PO 同步通过。**登记缺口（不排期）**：
  markdown／mermaid 渲染、应用内图片渲染、工具卡内联 diff；T446 不勾，Check 518 保持
  `missing`。

- **Hook 信任持久化与审计（2026-12-04，G4／T449 续／FR-820／ADR-114 修订）**：信任改为绑定
  **定义指纹**（id＋event＋matcher＋command 的 SHA-256）而非仅 ID，存于工作区库 `hook_trust`
  （迁移 v25，`hook_id` 主键、`fingerprint` 64 位十六进制、行数 ≤64、整体替换与 upsert）；配置
  改动、ID 不在注册表或指纹失配即回到未信任（配置不构成授权）。`whcode-app::hooks` 新增
  `HookDefinition::fingerprint`、`apply_trust`（只恢复完全匹配行）、`apply_persisted_trust`
  （能力 `hook.trust.read`）、`trust_persisted`／`revoke_persisted`（能力 `hook.trust.write`，
  写清单并审计 `permission_change` / `hook:<id>`，detail 只记指纹不记命令正文，审计失败回滚
  内存信任与清单行）。新增 `hook_trust` 3 条、hooks 4 条用例（hooks 合计 12 条）；`hook_trust`
  随工作区导出并列为可选表；CUI 新增 `whcode hook list`／`trust <id>`／`revoke <id>`
  （四端仅 CUI；`hook.list` 读、`hook.trust`／`hook.revoke` 写并审计），把信任持久化接成
  真实信号链（列表 → 信任 → 重载恢复 → 撤销，1 条 bin 用例）。ADR-114 §2.8 与
  `data-model.md` 记 v25。**登记缺口（不排期）**：
  真实子进程执行器、软链导入与导入 UI、GUI 信任面板、与 ZCode `.zcode/config.json` 的配置
  兼容；T449 不勾，Check 521 保持 `[exercised]`。

- **定时任务动作＝提示 turn（2026-12-04，G4／T450 续／FR-821／ADR-117）**：按用户批准，
  定时任务到期动作定为提示 turn。迁移 v24 给 `automation_tasks` 增 `prompt TEXT NOT NULL
  DEFAULT ''`（空串＝尚无动作，旧行保持可用、执行侧按“仅记录”处理，不伪造提示）；
  `AutomationTaskSpec.prompt` ≤4000 字符，`add`／`restore` 与 store `replace_all` 双向校验，
  超限显式拒绝不留半更新。`run_due` 回调改签为 `FnMut(&DueSlot, &AutomationTaskSpec)`，把
  槽位与该任务完整定义（含提示）送达调用方注入的执行侧；调度器仍不起 turn、不碰模型、不写
  事件，执行经装配根注入并复用全局有界执行器（ADR-106）。store 补提示往返与排序保真、
  app 补提示送达与往返保真用例（app automation 11 条、store 3 条全绿）。ADR-117 登记空串
  语义、上限、并发档案、已知限制与复审触发；`data-model.md` 记 v24。**登记缺口（不排期）**：
  serve／前端周期调用 `run_due`、提示 turn 的实际投递、重复投递建会话去重端到端、GUI／Web
  消费端；T450 不勾，Check 522 保持 `[exercised]`。

- **Web 服务端冒烟迁 Rust（2026-12-04，G5-02／T457／V-003／ADR-116）**：新增
  `whcode-xtask web-smoke [--exe] [--json]`，等价 `.github/scripts/web-smoke.py`——建会话、
  `serve --web` 起回环 https 服务（默认入站 TLS 档位），用 `rustls` 客户端把 workspace 内
  自签 `server-cert.pem` 作唯一信任锚，hostname 与链校验保持开启；判定 `/api/status`（信封含
  `schema_version`）、`/api/sessions`（`sessions` 非空数组）、`/`（HTML）三项路由与停止后无
  残留。`build-release.yml` Windows 两档与 FreeBSD 的 Web 冒烟步骤改走 Rust。实现要点：
  HTTP/1.1 请求与响应解析自写（不引入 HTTP 客户端 crate）；`Connection: close` 定界下服务端
  不发 TLS close_notify，按连接关闭定界处理并在头声明 Content-Length 时校验 body 读满
  （截断即失败）；`rustls` 0.23.46（工作区已锁）按 ADR-116 引入 `whcode-dev`，启用
  `ring` 提供者，并设为**可选特性** `web-smoke`（默认特性不编译 rustls／ring：否则任何
  `cargo run -p whcode-dev` 与 arm64 lane 的 workspace 主机构建都会把 ring 带进来）。
  arm64 lane 的 xtask 门禁在 msvc 主机编译，llvm-mingw 的 clang 会被 cc-rs
  截走并缺 MSVC 头（ring 的 `assert.h`，run 47238419960 实测），收尾阶段为后续步骤摘除
  llvm-mingw 并钉回 aarch64 msvc 主机工具链（与 platform-verification 的 ARM64 交叉检查
  同口径）。等价证据：真实 `whcode serve --web` 上两版均五项 PASS、退出码 0，stdout
  逐字一致、报告 JSON 逐字段一致（仅换行按仓库 LF 口径，Python 在 Windows 上写 CRLF）；
  xtask 单测 91/91。**未取得**：优雅停止项只证明“可停止且无残留”（SIGTERM 无法由安全 Rust
  发出，见 ADR-116 §2.4），可优雅停止仍由 Ctrl-C 路径承担；其余 17 个 Python 脚本未迁，
  Check 529 保持 missing。

- **NFR-204 组合判据迁 Rust（2026-12-04，G5-02／T457／ADR-025 修订记录）**：新增
  `whcode-xtask analyze-nfr204 <timeseries.jsonl>`，等价 `.github/scripts/analyze-nfr204.py`
  ——读长跑夹具的 sample／summary 行，算预热后 OLS 斜率与 t 分布 95% CI、相位对齐跨周期
  斜率、线程／句柄无持续增长、噪声带宽与三态结论（通过／违反／无权判定），写
  `nfr204-verdict.json` 并打印 `::notice` 摘要与 JSON。等价要点：判定完全由确定性 t 区间
  决定；bootstrap 区间为报告字段，复刻 CPython `random.Random(seed)` 的 MT19937
  （`init_by_array` 数组播种＋`genrand_uint32`＋`randrange` 拒绝采样）与 `repr(float)`／
  `round(x,4)` 口径，使 `ci95_bootstrap` 逐位对齐。`long-run.yml` 的 check-workflows／
  check-actions／analyze-nfr204 三步全部改走 `cargo run … whcode-xtask`，该工作流从
  `toolchain-no-python` 迁移缺口登记中移除（4 → 3）。等价证据：同一 `timeseries.jsonl`
  夹具上 verdict 文件逐字节一致、`::notice` 与 JSON 逐字一致（仅换行按仓库 LF 口径）、
  退出码 0；xtask 单测 99/99（新增 MT19937 抽样序列、t 插值、OLS、无持续增长、清理周期、
  Python 形状渲染 8 条）。**未取得**：科学计数法区间（`<1e-4` 或 `≥1e16`）未覆盖，显式
  登记为限制；其余 17 个 Python 脚本未迁，Check 529 保持 missing。

- **FreeBSD 硬门禁 red 修复（2026-12-04，非 G5 改动）**：`whcode-app/src/media.rs` 的
  `workspace_path_rejects_parent_dir_escape_and_foreign_roots` 硬编码 Windows 绝对路径
  `C:/work/ws`，在 FreeBSD 上被判为相对路径而恒红（T453 多模态 `ab3c666` 引入）。改用
  `std::env::temp_dir()` 构造平台无关的 root／inside／foreign 三个绝对路径，本地通过。

- **TUI 冒烟迁 Rust（2026-12-04，G5-02／T457／V-003）**：新增
  `whcode-xtask tui-smoke [--exe] [--json]`，等价 `.github/scripts/tui-smoke.py`——三项
  可自动化检查（`--version` 退出码与程序名、`doctor --json` 的 `schema_version` 与
  `duckdb_engine_version`、stdin 不可交互时优雅退出），报告 JSON 结构与 Python 版逐字段
  一致（换行按仓库 LF 口径，Python 在 Windows 上写 CRLF），四项真实控制台缺口继续显式
  登记。`build-release.yml` 的 Windows amd64／arm64 与 FreeBSD 的 TUI 冒烟步骤改走 Rust；
  三次调用统一把 stdin 接 null、超时改为显式失败项（Python 版会抛 `TimeoutExpired`）。
  同批把 `_safe_path` 抽成共享 `paths` 模块（`check-release`／`tui-smoke` 复用，并剥离
  Windows `\\?\` 前缀使输出文案与 Python 同形）。证据：真实 `whcode.exe` 上两版均三项
  PASS、退出码 0，报告 JSON 结构相等；缺可执行文件与路径越界的文案与退出码一致
  （越界按 xtask 约定为 2）。xtask 单测 84/84。

- **action 版本审计迁 Rust（2026-12-03，G5-02／T457／§5.1）**：
  `whcode-xtask check-actions` 补齐 `--online` 与 `--update`——`--online` 在离线判定
  （固定 SHA、清单 SHA、版本注释）之上逐 action 复核上游最新（`releases/latest`，非语义化
  tag 或 404 时退回 `tags?per_page=100` 取最高语义版本），不一致即失败并要求 `--update`；
  `--update` 按 workflow 引用刷新清单（版本、SHA、UTC 复核日期），输出与 Python
  `json.dumps(indent=2, ensure_ascii=False)` 同形。`platform-verification.yml` 的
  `action-audit` job 改走 `cargo run … check-actions --online`（`gh api` 作凭据与 HTTP
  适配，不新增网络依赖）。证据：真实仓库联网复核通过（清单内全部 action 均为上游最新）；
  同一 workflow 夹具上 `--update` 写出的 `action-versions.json` 与 Python 版逐字节一致；
  xtask 单测 77/77。清单复核日期随之刷新为 2026-12-03（UTC）。

- **发布门禁迁 Rust（2026-12-04，G5-02／T457／ADR-039 修订）**：新增
  `whcode-xtask check-release`，等价 `.github/scripts/check-release.py`——校验发布包
  唯一性与归档有效性（zip 扫描 EOCD、tar 按 gzip 魔数解压后读首个 tar 头）、文件名版本
  与 tag 一致（含预发布标识）、`.sha256` 两字段与实测摘要一致、安装验证记录首部行的
  包名／字节数／sha256 四方一致；`--record` 路径限制在 cwd 内。`build-release.yml` 的
  1 处 `--write` 与 3 处 `--tag --arch` 步骤改走 Rust，发布 job 补装锁定工具链。
  等价证据：25 组真实 zip＋tar.gz 夹具用例（成功路径、版本不符、0 字节与损坏归档、
  记录字段数／文件名／包名／字节数／摘要不符、`--record` 越界、目录缺失）stdout 与
  退出码逐字一致；xtask 单测 72/72。迁移中修复两处真实缺陷：`sha256_file` 的 1 MiB
  栈缓冲在 Windows 主线程溢出栈（改为 64 KiB 堆缓冲），成功文案误用记录完整路径
  （Python 只用文件名）。**未取得**：其余 20 个 Python 脚本未迁；Check 529 missing。

- **前端预算门禁迁 Rust（2026-12-03，G5-02／T457／FR-618）**：新增
  `whcode-xtask frontend-budget [--selftest]`——审计 JS gzip ≤ 50 KiB、CSS gzip ≤ 20 KiB、
  DOM 起始标签 ≤ 2000/页，禁止 `innerHTML`／`outerHTML`／`insertAdjacentHTML`、视频与
  自动播放、第三方字体、node 构建链产物，运行时路径禁止 `getContext(`／`probeGpu(`；
  自测覆盖 DOM 计数、注释与注入禁令。`platform-windows` lane 的前端预算步骤改用 Rust。
  同输入对照：Rust `flate2` 的 gzip 量值比 Python `gzip.compress` 小约 1—2%
  （app 11566 vs 11795 B、chat 7979 vs 8175 B、CSS 6004 vs 6123 B），预算判定与退出码
  一致，差异已在工具链政策登记。**未取得**：其余 21 个 Python 脚本未迁；Check 529 missing。

- **Python 防复活门禁与 docs-gates CI 切换（2026-12-03，G5-02／T457／FR-828）**：新增
  `whcode-xtask toolchain-no-python`——扫描 `.github/workflows/**` 命令位置的
  `python`／`python3`／`py`／`pip`／`pip3`，迁移期仍调用 Python 的 4 个工作流
  （`platform-verification`、`build-release`、`codeql`、`long-run`）逐项登记原因，
  新增未登记执行即失败；注释、包名与 `echo python` 不算执行；植入样本与多行 shell
  块测试覆盖，xtask 单测 55/55。CI 的 `docs-gates` job 除 `coherence` 外全部改走
  `whcode-xtask`（新增锁定工具链安装与 xtask 构建步骤），该 job 的 10 处 Python
  调用被移除；`platform-windows` lane 的 9 个门禁步骤（eol／docs-style／knowing-first／
  adr-limits／standards-baseline／counts／traceability／workflows／check-actions）同步
  切到 xtask。**未取得**：其余 22 个 Python 脚本、`platform-windows` 的
  setup-windows-llvm／smoke-sensenova／web-ui-check／frontend-budget、FreeBSD 的
  tui-smoke／web-smoke 与 build-release／codeql／long-run 的 Python 步骤、
  `check-actions --online`／`--update` 未迁；Check 529 missing。

- **side pane 管道式终端（2026-12-03，G2 收口项／T443／FR-814／Check 515 部分取证／
  ADR-115）**：GUI 声明 `TerminalHost`／`TerminalSession`（不触进程），装配根注入实现；
  `whcode-platform` 提供交互式 shell 与行结束符（Windows `cmd /Q /K`、类 Unix `$SHELL`），
  `whcode-bin` 以标准进程管道运行 shell：stdout／stderr 各一读线程、逐行经有界同步通道
  （容量 16）交付、关闭即 `kill`＋`wait`。GUI Terminal 标签提供行输入与最近 200 行只读
  输出，缓冲 500 行／64 KiB 有界并标记截断；订阅流由读线程唤醒，无定时器。明确不支持
  PTY、ANSI 屏幕与交互式 TUI（限制与复审触发见 ADR-115）。新增 5 个 i18n 键 ×13 与 PO
  同步；gui 2 条、bin 1 条用例；无 `unsafe`、无新增依赖。

- **G1 浏览器视觉冒烟（2026-12-03，T439 第六批／FR-810／Check 511 证据补强）**：以
  `whcode serve --web --tls off --bind 127.0.0.1:8791 --workspace artifacts/web-demo`＋
  Chrome 无头（CDP）加载 `/chat?session=S-OPEN-1`（含 `TurnStarted` 但无 `TurnFinished`
  的未结束回合），端到端断言：投影容器已显示、3 条投影行（turn 头／工具调用／时间线标记）
  已渲染、服务端直出历史已让位（`[data-role=entry]` 清零）、turn 头状态文案“进行中”且
  `data-state=running`、未出现“已完成”文案、工具行显示 `read_file`、标记显示
  `assistantattempt: provider_error`（9/9 全通过，`artifacts/projection-g1-browser-smoke.txt`）。
  补强了此前“浏览器真实 WS 视觉冒烟未取得”的缺口（负极性在真实渲染链路成立）。
  **CI 回填（2026-12-03）**：推送 `a6f5573` 后 platform-verification run `47004209406`
  success（`platform-windows`／`platform-freebsd`／`measurements` 均 success），CodeQL run
  `47004209404` success（`analyze-rust`／`analyze-javascript`／`analyze-actions`），
  `xtask code-scanning` 复核 0 条 open 告警。G1 收口：T439 与 Check 511 勾选，矩阵 A／L
  两行升“已对齐”。

- **工作台组织态与分屏（2026-12-03，G2／T442 剩余／T443 部分／FR-813／814／Check 514／515
  部分取证）**：迁移 v20 `sessions.last_read_seq`（未读＝游标后事件数，读取层兜底 0；
  `session_read_mark` 审计，撤销回 0）、v21 `session_drafts`（每会话一行，正文上限
  16 KiB，超出显式拒绝；`session_draft` 审计只记字节与清空标记，不记正文；随会话删除与
  导出清理）、v22 `ui_layout` 单行布局（窗格 1—4、焦点唯一、会话引用与宽度）。app 门面新增
  `SessionReadMark`／`DraftSave|Load|Clear`／`LayoutSave|Load`／`FileChanges`，权限统一按
  `SessionRead`；文件变更摘要取前像表路径聚合（最多 8 条，不含正文），通知队列 8 条有界且
  焦点会话不重复提示。GUI（全程 iced 原生）：侧栏 `•N` 未读标记、顶栏已读／未读可撤销、
  会话切换与窗口关闭保存并恢复草稿、1—4 窗格并排（焦点窗格完整对话，其余只读预览）、
  点击标题／F6 轮转焦点、窗格数快捷条、关闭窗格不发停止命令、启动恢复布局。Web（仅 Web
  产品）新增 `POST /api/sessions/read|draft|draft/load`，经同一命令门面并沿用 commandId
  幂等；布局为 GUI 专属，登记差异。会话行新增读取层 join 派生的 `tasks_total`／
  `tasks_active`（`running`／`ready`／`blocked`），侧栏行尾显示 `·进行中/总数`，不复制
  任务状态；侧栏 14 行一页、末页夹紧，筛选／排序回第一页。store 5 条、app 3 条、
  gui 6 条、web 1 条新用例全绿。
  **任务草稿 pane（2026-12-03 追加）**：侧栏“新建草稿”打开未持久草稿，不写库、不产生
  session；首发输入经 `promote_draft` 以首行（≤60 字符）为标题创建正式会话并原地绑定，
  关闭草稿不删除会话。**side pane（同日追加）**：右侧面板含 Files／Tasks 两标签；文件树
  由装配根 `WorkspaceTreeSource` 按需读单目录（相对路径与根前缀校验、不跟随符号链接、
  单目录 200 条上限并标记截断），GUI 懒加载＋展开缓存、文件点击只读预览（200 行渲染
  上限）；任务标签按选中会话取只读快照（100 行上限）。**side pane Diff 标签（同日
  追加）**：第三个标签复用当前会话 diff 快照，渲染 100 行上限，折叠与二次脱敏沿用 Diff
  视图同一口径（`fold_diff_lines`／`redact_diff_text`），空快照显式空态；gui 77/77 绿，
  新增 1 条用例。**Web 组织态（同日追加）**：会话
  列表同源渲染置顶 `★`、未读 `•N`（`aria-label` 带未读条数）与 `·进行中/总数`，组织态
  字段纳入重绘签名，未读行仅加粗不改色、无新动效；新增“仅未读”筛选
  （`/api/sessions?unread=1`，读取层先过滤再 `LIMIT`，搜索/排序/归档参数可组合）。
  新增 `web.session.unread`／`web.session.unread_only`／`web.session.group_pinned`／
  `web.session.page_prev|next|label` 键 ×13 套目录与 PO 同步。**置顶分区与分页（同日
  追加）**：目录服务新增 `Pinned` 分组（置顶在前、活跃次之、归档末位）与 `offset` 窗口；
  `/api/sessions` 接受 `page`／`page_size`（封顶 50）并返回 `total`，Web 侧栏按 20 条／页
  渲染上一页／下一页与页码，单页时不渲染分页条，筛选／排序回第一页。**未取得**：终端
  标签与 Browser 等 side pane 余项（Browser 属已登记的有意差异，不内嵌浏览器引擎）；
  **GUI 置顶分区（同日追加）**：侧栏按置顶／活跃／归档三段渲染，置顶行保留 `★` 标记；
  `gui.session.group.pinned` 键 ×13 套目录与 PO 同步；gui 77/77 绿。
  **CI 回填（2026-12-03，push `9b29525`）**：platform-verification run `47174986212`
  success（docs-gates 通过）、codeql run `47174986201` 三语言 success、本地
  `xtask code-scanning` 0 条 open 告警。Check 514／515 均为 `exercised`，因 desktop GUI
  探针（run `47180706520`／`47191485940`）在托管 runner 上按键注入未送达（四主题截图颜色
  与资源预算正常；属无交互桌面前台焦点的环境阻塞，跨两个 commit 稳定复现、非本批回归）
  而未勾选；T442／T443 保持进行中。

- **设置与预览（2026-12-02，G3／T445 剩余／T446 剩余／FR-816／817／Check 517／518 部分
  取证）**：GUI 设置项可持久化可撤销——新增 `whcode_gui::{UiPreferences, SettingsStore,
  FontsSource, FontRow}`，装配根 `whcode-bin::ui_settings` 以工作区配置目录 `ui.json`
  （版本 1、16 KiB 上限、原子替换、缺失为默认、损坏／未知版本显式报错）保存主题偏好，
  启动时覆盖配置并在失败时显式回退。高级面板新增外观（六主题即时切换＋恢复默认＋保存
  反馈）、供应商（模型目录刷新入口）、字体（只读状态与 complete／total 摘要）三节。
  预览统一到 `whcode_app::preview`（GUI／Web 同一白名单、根内校验与 256 KiB 上限；
  Office／PDF／PPTX 与图片按类型委托 `whcode_platform::open` 系统打开，桌面端无 WebView）；
  Web 新增 `GET /api/preview`（surface `view.preview`）。diff 视图默认折叠长段上下文并可
  展开，行文本二次脱敏（Bearer／`sk-`／`token=` 等）。新增 20 个 i18n 键，13 套目录与 PO
  同步。验证：gui 67/67、bin `ui_settings` 2/2、app preview 4/4、web preview 路由 1/1、
  platform open 1/1。**未取得**：字号、插件／Hook 设置面、供应商能力徽标、配额面板
  （无数据源，登记缺口）、markdown／mermaid 与应用内图片渲染、工具卡内联 diff、Web diff
  折叠；Check 517／518 不勾，矩阵按“部分／有意差异”登记。

- **Web 前端消费投影行（2026-12-02，G1／T439 第五批／FR-810／Check 511 部分取证）**：新增
  `crates/whcode-web/frontend/projection.js`——浏览器侧等价 `ProjectionStore`（快照原子
  替换、schema 版本拒绝、增量 upsert／removed 整帧应用、迟到／重复帧丢弃、gap／epoch／
  无 base 要求重同步、`applyResume` 续传）与 `turnStateKey` 封闭状态映射（只有
  `completed_success` 映射“已完成”，未知原因落 `unknown`）。`chat.js` 以 ESM 导入该模块：
  载入即取 `GET /api/chat/projection` 快照，WS `open` 发 `projection.resync`（带
  `epoch`＋`seq`），消费 `projection.snapshot`／`resume`／`delta`／`error` 帧并按投影行
  渲染 turn 头（状态徽标）／用户输入／assistant 正文／工具调用／交付物／时间线标记；
  同 `epoch` 且 seq 更小的陈旧快照到来自动改走续传（防状态倒退）；服务端直出历史在投影
  接管后让位（无 JS 时仍可读）。`/projection.js` 进入静态资产白名单与前端预算审计
  （chat gzip 7975 B、CSS 5959 B、DOM chat 42，均达标）；十三套目录新增 `web.projection.*`
  共 10 键并同步 PO。新增契约测试：线格式逐字段固定、投影模块接线与语义锚点、turn 状态
  仅成功态映射完成、渲染端不得推导完成态；本地 bun 冒烟 31/31
  （`artifacts/projection-g1-bun-smoke.txt`）。**未取得**：浏览器真实 WS 视觉冒烟与 CI run
  回填；T439 与 Check 511 不勾，矩阵 A／L 两行保持“部分”。

- **G5 收尾批次：代码复核、Code Scanning 门禁迁移与依赖修复（2026-12-02，T456／T457／
  T459／Check 528）**：产出 `artifacts/crate-review-2026-12-02.md`，对 17 个成员 crate＋
  `tests` 按 ADR-108 四级判据复核（基线 `4588f8d` 全量 74 个测试二进制、1590 passed、
  0 failed；结论保持 18、重构 0、重写 0、退役 0；登记 app／gui／bin 结构债与 4 项证据
  缺口），T456 与 Check 528 取证完成。`check-code-scanning.py` 迁为
  `whcode-xtask code-scanning`（`gh api` 分页、阻塞 exit 2、告警 exit 1、零 open exit 0），
  `platform-verification.yml` 的 `code-scanning` job 改为 Rust 入口；真实仓库复核 0 条
  open 告警。`requirements-dev.txt` 的 Pillow 由 11.3.0 升至 13.0.0，修复 60 条
  Dependabot 告警（5 critical／36 high／19 medium）。CI run 46861399086（`88d30da`）success。
  **未取得**：其余 22 个 Python 脚本未迁、`toolchain_no_python` 契约未建；G1—G4 未执行，
  Check 529／531 保持 missing。

- **会话目标（Goal）核心面（2026-12-02，G4／T447／FR-818）**：新增 `GoalChanged`
  log-only 事件（`Critical`，最新一条即当前目标，随分叉与恢复重放）；`whcode-store::goal`
  提供整值替换原语（`record_goal`／`current_goal`，状态 `active`／`paused` 封闭校验）；
  `whcode-app::goal` 负责命令分类（`/goal`、`/target`、`/goal replace`、`/goal resume`、
  空命令、未支持动作 `show`／`pause`／`clear` 显式拒绝）与权限（`SessionPlan`），文本
  上限 2000 字符；命令门面新增 `GoalSet`／`GoalResume` 与 `CommandOutcome::Goal`；投影
  将最新目标暴露为单行 `ProjectionRow::Goal`；turn 入口加护栏，目标命令绝不降级为普通
  提示词（负极性用例断言不产生对话事件）。app 目标用例 4 项、投影用例 1 项、turn 护栏
  用例 1 项全绿；`clippy -D warnings` 绿。**未取得**：运行中入队保序、计划模式退出确认、
  GUI/Web 消费端接线；T447 不勾，Check 519 保持 missing。

- **供应商解析链审计与能力徽标（2026-12-02，G4／T452／FR-823）**：审计报告
  `docs/analysis/supplier-resolution-2026-12-02.md` 确认发送／切换／恢复三条路径收敛到
  `ProviderRegistry::find` 与 `profiles()`，未注册名不静默回落，目录缺失回退自由输入。
  模型目录条目新增声明式能力徽标 `capabilities`（闭集 `tools`／`vision`／`reasoning`／
  `long_context`；未知与重复由 `validate_models` 拒绝，未声明即空），随 `ModelOption`
  进入 `llm.models` 摘要（`id(徽标,…)`）与 Web `/api/llm/models`。Coding Plan 按剖面
  承载（无剖面即关闭、凭据来自环境变量不落库、删剖面即撤销），不建账户子系统。
  llm／app／bin 定向用例通过。**前端消费（2026-12-03 续）**：Web `chat.js` 模型下拉与
  badge 以闭集能力拼接展示（`label · caps`，未声明即空、不猜测）；GUI 模型摘要经
  `format_catalogue_model` 拼入 `id(capabilities)`。Web 98 用例、前端预算（chat.js
  gzip 8175 B ≤ 51200）通过。**未取得**：Coding Plan 开关 UI 面（默认关闭、按剖面承载，
  登记缺口不排期）；GUI 思考深度／模式徽标消费。

- **多模态输入与设备权限面（2026-12-03，G4／T453／FR-824）**：ADR-112 立输入边界与默认
  拒绝的设备授权面。`whcode-app::media`：图片类型闭集 png／jpeg／webp 按魔数嗅探（不信
  扩展名／声明 MIME），单件 5 MiB、单条总量 20 MiB、数量 8 张，工作区词法路径（拒 `..`
  与非根前缀），6 个稳定错误码转 `parse_error`（不可重试），整体拒绝不做部分接受；
  `whcode-app::device_face`：浏览器／CUA／设备模拟器三能力固定槽默认拒绝、显式授权、
  立即撤销、相互独立，默认安装清单不含设备控制。app 11 项新用例全绿（media 6／
  device_face 5），clippy `-D warnings` 绿；标准基线登记 ISO/IEC 15948:2004、
  ITU-T T.81、RFC 9649 的“仅签名嗅探”判定。**登记缺口（不排期）**：附件上传入口、
  浏览器／CUA 执行后端、授权持久化与审计事件；Check 525 只对已取得的校验与授权门取证。

- **反馈包、诊断导出与更新确认（2026-12-03，G4／T454／FR-825）**：ADR-113 立“默认脱敏、
  有界、显式”的反馈与更新口径。`whcode-app::feedback`：诊断包只含清单与调用方提供的事实
  行（不读会话正文／事件载荷），`redact_text` 对敏感键、`sk-` 前缀、`Bearer` 后续词与
  私钥标记换 `[REDACTED]`；行数 200、每行 200 字符、整包 64 KiB 上限，裁尾标 `truncated`；
  `build` 返回已脱敏预览，`write` 显式且不覆盖（不调用即不落盘）；`UpdatePreference`
  默认关闭，`require_consent` 关闭时返回 `update_disabled`，显式启用可撤销、从不自动
  下载／安装。6 项新用例；标准基线登记 ISO/IEC 29100:2024 与 TUF 1.0.37。**登记缺口
  （不排期）**：上传通道、崩溃捕获、发布说明页面、更新后端与 GUI／Web 入口。

- **全局有界执行器与并发收口（2026-12-03，G4／T455／FR-826）**：新增
  `whcode-runtime::executor`——进程级唯一 CPU 闸门（`min(可用并行度, 8)`）与 I/O 闸门（4），
  惰性初始化、不建线程；MCP 握手与工作区文件索引由“每调用新建闸门”改为共用 `io_gate()`，
  消除聚合并发放大。档案 `docs/analysis/concurrency-closeout-2026-12-03.md` 逐面登记 8 个
  并行面（2 已并行、6 书面串行理由）。同夹具测量：48 目录×100 文件、3 轮累加
  `serial=37ms bounded=16ms shards=49`（本地单次，约 2.3 倍），宽松回归断言通过；执行器
  3/3、文件索引 5/5 用例绿。**登记缺口（不排期）**：turn 独立工具、LSP、检索、Web 工作池、
  门禁与 GUI 后台的并行接入；分位数与 RSS／线程／句柄测量未取得（Windows perf 通道），
  本地样本不作性能结论。

- **自动化任务持久化（2026-12-03，G4／T450 续／FR-821）**：迁移 v23 `automation_tasks`
  （schema 23、`TABLE_COUNT=25`）保存任务配置与恢复状态（启用位、`last_slot`、
  `attempts`）；store `automation::list/replace_all` 事务整体替换、行数 ≤16、坏值报错
  不静默跳过；app 新增 `restore`／`load`／`persist`，重启后按原状态恢复且保留“重新启用
  跳过积压”语义。导出清单含该表并列为可选表（旧导出缺表按无任务导入）。store 3 条、
  app 2 条新用例，store 212 条全绿。**驱动函数（同日续）**：`run_due` 加载→取到期→回调
  串行执行→记录结果→持久化；同一槽跨重载不重复产出，失败达上限自动停用并落库；2 条新
  用例。**登记缺口（不排期）**：周期驱动调用方（serve／前端尚未调用 `run_due`）、
  重复投递建会话去重端到端、GUI／Web 消费端；T450 不勾，Check 522 以 `[exercised]` 记录
  已取部分。

- **声明式工作流依赖调度（2026-12-03，G4／T448 续／FR-819）**：新增
  `whcode-app::workflow`——步骤以数据描述（id／依赖／提示／超时），规划期校验唯一性、
  依赖存在、无环（拓扑序按声明稳定）与上限（16 步、提示 4000 字符）；`ready` 返回声明序
  就绪批次（≤2，对齐子代理在途上限），`complete` 解锁依赖，`fail` 只把传递依赖标
  `skipped`、无依赖分支继续；纯内存、不写库、不建线程。5 项新用例。**登记缺口（不排期）**：
  真实子 turn 后台接线、事件镜像与 UI 颜色／模型／工具徽标；Check 520 以 `[exercised]`
  记录状态机与工作流部分。

- **Hook 生命周期与信任审批（2026-12-03，G4／T449 续／FR-820）**：ADR-114 立“默认拒绝、
  显式信任、立即撤销”的 Hook 口径。`whcode-app::hooks`：四事件闭集（session_start／
  pre_tool／post_tool／session_end）、matcher（`None` 全匹配；竖线分隔的精确名或 `*`，
  ≤8 模式，shell 元字符拒绝）、`ready` 把已信任与待审批分列、`trust`／`revoke` 立即
  生效、Hook ≤16、命令 ≤2000 字符；不执行命令、不建线程、不触库。5 项新用例。
  **执行入口（2026-12-04 续）**：`run_ready` 只把已信任且匹配的 Hook 交给注入执行器；
  未信任只记入待审批清单、永不调用；失败记入结构化清单并继续后续（失败隔离），撤销立即
  生效；2 项新用例。**`$` mention（2026-12-04 续）**：GUI composer 末尾 `$前缀` 显示技能
  候选行（前缀过滤、≤8、大小写不敏感），点击把 token 替换为 `$name `；只看既有技能目录
  快照，不扫描正文、不执行 Hook、不发模型，1 项新用例。**外部只读扫描（同日续）**：
  `skills::scan_external` 只读扫描工作区级六来源
  （claude／codex／opencode／trae／qwen／roo），只收录含合法 `SKILL.md` 的直接子目录，
  坏 frontmatter／超 1 MiB 记警告跳过，总数 ≤64 截断并记警告；不复制、不建链、不执行，
  2 项新用例（含只读断言）。**外部复制导入（2026-12-04 续）**：`import_external_skill`
  把外部技能复制到工作区（目标已存在不覆盖、文件数 ≤256／体积 ≤32 MiB、跳过符号链接、
  坏源与非法目标名拒绝），2 项新用例。**工作区配置加载（2026-12-04 续，用户选定先做
  配置）**：`load_workspace_hooks` 读取 `.whcode/hooks.json`（≤64 KiB 解析前拒绝、未知
  字段忽略、`enabled:false` 不注册、JSON／事件名／定义非法整体拒绝），加载即未信任，
  配置不构成授权；与 ZCode `.zcode/config.json` 有意不同（ADR-114 §2.7），1 项新用例。
  **登记缺口（不排期）**：Hook 真实子进程执行器与信任持久化／审计、软链导入与导入 UI、
  用户级来源与 GUI 信任面板；
  Check 521 以 `[exercised]` 记录已取部分。

- **Goal 验证分界模型（2026-12-03，G4／T447 续／FR-818）**：新增
  `whcode-app::goal_verification`——对齐 ZCode `goal-verification-divider.md`：行身份
  `goal:<target>:iteration:<n>`，同一迭代 started 与终态共用一行；迭代只在 `start` 推进；
  终态 `completed`／`failed_closed`／`cancelled`，`passed=true` 判定完成，`failed_closed`
  与畸形结果失败开放并保留原因，取消不完成；迭代上限 32、超限拒绝不回绕。纯内存、不跑
  验证器、不写事件。5 项新用例。**登记缺口（不排期）**：todo 摘要分组视图、
  验证器后端与投影接线；T447 不勾，Check 519 保持 `[exercised]`。

- **TUI 目标摘要（2026-12-04，G4／T447 续／FR-818）**：`ViewSnapshot` 新增
  `goal_summary`，由装配根准备层生成（当前 Goal 截 60 字符＋待办完成/总数，读失败或无
  目标为空、不伪造）；TUI 对话视图顶栏追加显示；新增 13 套 `tui.goal.summary`／
  `tui.goal.summary_no_todos` 键并同步 PO。TUI 新增 1 条用例（有目标显示／无目标不占位），
  tui 83 条全绿。**未取得**：todo 摘要分组、验证器后端与投影接线。

- **会话分享脱敏边界补测（2026-12-02，G4／T451／FR-822）**：本地脱敏导出（`session share`，
  redacted 级、自校验 sha256、事件／字节上限、不覆盖）已随 T261 交付；本批补端到端用例，
  断言工具事件载荷中的嵌套 `api_key`／`password` 不进入分享包、普通正文保留。SSH 白名单
  与 TOFU 未改动；手机远控与 Bot 在矩阵登记“有意差异／不排期”。app 分享用例 5/5 通过。

- **剩余对齐任务立项与分组执行（2026-12-02，ADR-110／T459／Check 531）**：新增
  ADR-110（分组执行与并行边界）、任务书 v5 与 `specs/003-alignment-execution/`
  四件套（spec／plan／tasks／checklist）。五组：G1 投影事实源收尾、G2 工作台组织态与
  分屏、G3 设置与预览、G4 能力面与并发（G1—G4 可并行）；G5 收尾不并行，负责 T456／
  T457 剩余、CI 回填、全量门禁与补遗结束。约定文件所有权、迁移号分段（G2 0020—／
  G3 0030—／G4 0040—）、接口冻结与共享文件只追加。主账本新增 T459／Check 531，
  计数声明更新为 459 任务／531 Check。`counts`、`traceability`、`docs-style`、
  `adr-limits`、`coherence pre/end` 通过。**未取得**：五组尚未执行，Check 531 missing。

- **会话置顶组织态（2026-12-02，T442／FR-813）**：迁移 v19 增加 `sessions.pinned`
  （可空列，读取层兜底 FALSE，`STORE_SCHEMA_VERSION=19`）；`whcode_store::set_pinned`
  全有或全无并在同一事务写 `session_pin` 审计；列表查询按置顶优先；`SessionRow.pinned`
  进入会话形状（`session_value`）；`FrontendCommand::SessionPin` 经门面执行（权限沿用
  `SessionArchive`，返回更新行）；GUI 顶栏“置顶／取消置顶”、侧栏与主视图 iced 原生 `★`
  标记、侧栏排序置顶优先（归档仍最后）。store/app/gui 各有新测试；bin/tui 兼容修复；
  gui 64、app 330、store 204、bin 166、tui 82、web 92、cui 32 全绿。**未取得**：未读／
  草稿、Web 写面；T442 不勾，Check 514 保持 missing。

- **原生 GUI 三项 UI 功能对齐（2026-12-02，T442／T445／T446；ADR-026 铁律）**：
  1) Tasks 视图按状态分组（固定序、未知状态末组、组头计数；行内动作仍按原下标）；
  2) 设置面板新增“快捷键”节（全部动作名＋生效绑定＋冲突提示，13 套语言键）；
  3) 文件只读预览：`FilePreviewer`／`FilePreview` 接口＋iced 原生面板（≤400 行），
  命令面板“预览工作区文件”复用 `@` 候选；装配根校验相对路径与根内边界、普通文件、
  256 KiB 上限（字符边界截断）与 NUL／非 UTF-8。全程 iced 原生，**未改任何
  `frontend/*.html|js|css`**。gui 63/63、bin 168/168。**未取得**：置顶／未读／草稿、
  其余设置项、Web／Office／PDF／图片预览；T442/T445/T446 不勾，Check 514/517/518
  保持 missing。

- **写请求 commandId 幂等与投影状态封闭（2026-12-02，T439／FR-810，复核补遗）**：
  `api::request_command_id`（有界 ASCII 校验；非法显式 400）与 `api::CommandLedger`
  （≤64 条、只记 2xx）；`serve::respond` 命中台账回放原响应、执行成功后记账、失败
  不记账（允许同 ID 重试）。投影 turn 头状态改封闭词表 `TURN_STATES`——未知终止原因
  记 `unknown`，不再透传原始字符串；补负极性测试（无 `TurnFinished` 时 turn 不得
  completed／failed）。app 329/329、web 92/92、bin 167/167。**未取得**：前端改用投影行、
  UI 负极性端到端；T439 不勾、Check 511 保持 missing。

- **融洽性门禁两处缺陷修复（2026-12-02，全量复核）**：
  1) `coherence.py --phase mid --independent` 的反向路径二把目录级手段路径
  （`crates/whcode-app`、`crates/whcode-dev`）与 `git ls-files` 的文件集合直接比对，
  目录永远“未跟踪”，对 T436／T439 产生 COH-IND-01 假阳性；现按“其下存在已跟踪文件”
  判定父目录，复跑 disagreements=0。
  2) `crates/whcode-dev/src/bin/xtask/traceability.rs` 的测试夹具与注释含幻影 FR 编号，
  触发 COH-A6-03；夹具改用真实 FR 编号。反例台账补 COH-CE-011 并更新 COH-CE-010。
  `coherence end --strict`：counterexample=3（均为已登记 A1 存量）、unregistered=0、退出 0。

- **WS 投影实时增量与客户端 resync（2026-12-02，T439／FR-810）**：`ProjectionCache`
  （≤16 会话、同会话变化才产出增量）；`whcode-web::broadcast` 每订阅者投影水位
  （≤8 会话）与每订阅者一条 resync 请求槽，增量只发给 `epoch` 相同且
  `base.seq == from_seq` 的订阅者（对不上者跳过，交客户端 resync）；装配根 `serve`
  解析 `{"type":"projection.resync",…}` 并在同 tick 应答快照／resume（连接被 turn
  占用回 `busy`），事件轮询后按受影响会话（≤8）重算并广播 `projection.delta`
  （200 ms 节流、无变化不发帧）。app 328/328、web 90/90、bin 166/166。**未取得**：
  前端改用投影行、Web 写路由 `commandId`、UI 负极性端到端；T439 不勾、Check 511
  保持 missing。

- **V4 投影协议核心与命令幂等（2026-12-01，T439／FR-810）**：`whcode-app::projection`
  新增行身份（`row_id`）、`DeltaOp`／`ProjectionDelta`、有界增量保留窗
  （`MAX_PROJECTION_DELTAS=64`）与 `ProjectionLog` 重同步裁决
  （no_base／epoch_mismatch／base_ahead／window_exceeded／resume）；订阅端
  `ProjectionStore` 实现快照原子替换、版本拒绝、重复／迟到帧不覆盖、gap／epoch
  要求重同步；快照带 `epoch`（进程级）与 `seq`。写命令新增 `CommandId`、
  `CommandEnvelope`（`baseRevision`）、`CommandAck`（accepted／duplicate／stale）
  与有界 `CommandDedup`，`execute_envelope` 保证 stale 不执行、重放不重复执行、
  失败不记账。Web 新增 `GET /api/chat/projection/resync`（同水位空 resume；缺 base／
  epoch 不同／base 超前回快照并带原因码）。app 327/327、web 86/86。**未取得**：WS
  实时 delta 泵与客户端 resync 握手、前端改用投影行、`commandId` 接入 HTTP 写路由；
  T439 不勾、Check 511 保持 missing，矩阵“部分”。

- **原生 GUI 命令面板与快捷键（2026-12-01，T444／FR-815）**：新增
  `crates/whcode-gui/src/palette.rs`（纯逻辑）：21 条命令注册表（来源分组对齐 ZCode：
  `Suggested`／`Chat`／`Navigation`／`Panels`／`Configure`／`App`）、`Shortcut` 解析与
  平台主修饰键显示、同键多动作冲突检测（冲突键不执行任一动作）。GUI 接线 `Ctrl/Cmd+K`
  打开面板并以 `operation::focus` 聚焦搜索框，支持名称／别名／来源过滤、来源 tabs、
  `↑/↓` 循环、`Enter` 执行既有 `Message`（与菜单同一权限与审计路径）、`Esc`／点外部
  关闭、结果窗口化 8 行；面板页脚显式提示冲突。`ui.shortcuts`（动作 id → 绑定串）在
  `Config::from_json` 加载期校验（未知动作、非法绑定、裸字符键、超上限显式拒绝），
  经 `RunOptions.shortcuts` 注入。i18n 新增 24 键已入 13 套目录并同步 PO。gui 61/61、
  domain i18n 17/17、bin config 13/13。**未取得**：实机焦点与截屏（Check 516 保持
  `[unobserved]`）；Tasks／Files 范围搜索未实现（矩阵登记“部分”）。

- **原生 GUI 用量面板（2026-12-01，T445／FR-816）**：新增
  `whcode_app::panels::usage_anchor`（`UsageAnchorView`，读 `usage_anchor` 单行并派生
  字符/token 比，无锚点为 `None`）；`PanelsSnapshot.usage` 经装配根填充；原生
  `panels_panel` 增“用量”区（标题 `settings.panels.usage.title` 已入 13 语言目录并同步
  PO；行内只放数据字段与数值，无锚点显正确的空）。全程 iced 原生，不涉 Web HTML。
  app 320、domain 90、gui 50、bin 161、tui 82 全绿。**未取得**：其余设置项、配额面板。

- **Rust-only 工具链迁 check-coverage（2026-12-01）**：`whcode-xtask` 新增
  `coverage [--json <file>]`，等价 `.github/scripts/check-coverage.py`（FR-762／ADR-060 项 I）：
  阈值 90.0%、试点 crate `whcode-app`／`whcode-store`、crate 级 `lines.count/covered` 汇总；
  工具缺失或 JSON 无法解析一律失败，不得假绿。实跑 `whcode-app` 17432/19494＝89.42%、
  `whcode-store` 10506/11713＝89.70%，低于阈值退出 1（CI 非阻断，FR-762；既有真实缺口）。
  T457 门禁由 10 增至 11，`whcode-dev` 48/48 单测，`python-inventory` 34/34 一致。

- **原生 GUI 会话活泼性（2026-12-01，T442／FR-813）**：新增
  `whcode-store::directory::active_session_ids`（只对列出 id 查询未结束 turn，避免长事件表
  全表 GROUP BY）与 `ViewSnapshot.active_sessions`；装配根 `build_sessions` 填充；GUI 的
  会话视图（`session_line`）与侧栏（`sidebar_session`）均在运行中会话前渲染原生 `●` 标记
  （iced 文本，遵守 ADR-026，不经 WebView／HTML）。store 1/1、gui 1/1；app 318、tui 82、
  gui 50 全绿。**未取得**：置顶／未读（需组织态字段与迁移）、任务分组、文件变更摘要、
  通知路由。

- **构建体积、缓存与及时清理（2026-12-01，用户指令）**：新增任务书 v4 修订
  `source-whcode-taskbook-v4-rev-2026-12-01.md`（TB-14）、ADR-109、FR-829、NFR-226、
  T458、Check 530；`Cargo.toml` 增加 `[profile.dev] debug = "line-tables-only"` 与
  `[profile.release] strip = "symbols"`；新增 `whcode-xtask cache report|prune [--apply]`。
  清理前 `target/` 64.60 GiB（debug 62.05 GiB、release 2.55 GiB、`whcode.exe` 31.40 MiB）；
  `cargo clean`＋`clean.py --scope all --apply --record` 删除 395/401 个对象
  （`artifacts/clean-run-20261201-102647.json`）；strip 后 release 25.44 MiB ≤ 40 MiB，
  重建后 `target/` 3.75 GiB、debug 2.45 GiB（部分构建）。`cache prune` 通过 `cargo run`
  调用时因 xtask 自身位于 `target/debug`，Windows 拒绝删除运行中的可执行文件；工具返回 2
  并提示直接 `cargo clean`，本批清理据此执行。证据：`artifacts/build-cache-2026-12-01.txt`。
  **未取得**：CI 缓存命中率、FreeBSD／ARM64 体积、发布包 zip／tar.gz 实测。

- **ZCode 4.0 对齐任务书 v4 与 Web 会话布局试点（2026-11-30，用户指令）**：新增
  `specs/001-whcode-harness/source-whcode-taskbook-v4-zcode40-alignment.md`（TB-06—TB-13），
  以 ZCode `v4.0.0`（commit `a4b44451`）为唯一对齐基线；新增 ADR-105（功能与 UI 1:1
  对齐总纲）、ADR-106（并发优先全局要求）、ADR-107（Rust-only 工具链与 Python 禁令）、
  ADR-108（既有代码复核与重写分级）；新增
  `research/zcode4-comparison/`（版本锚定、craft-anything 净室方法论、16 域功能清单、
  UI 表面对等清单）与 `docs/guides/zcode4-alignment.md`、`docs/guides/rust-toolchain-policy.md`；
  spec 新增 FR-809—FR-828、NFR-223—NFR-225，tasks 新增 T438—T457，checklist 新增
  Check 510—529；AGENTS 增补对齐、并发优先与工具链边界。**试点 T440／Check 512**：Web
  对话页改为消息区与 composer 共享同一滚动视口，dock 在视口内 sticky，底部 16px 留白在
  视口外，主列按 864／1280 断点收窄；`cargo test -p whcode-web` 85/85，前端预算通过
  （JS gzip chat 6001 B、CSS 5719 B、DOM chat 40）。**未取得**：浏览器视觉冒烟与 CI run；
  GUI／TUI 收口（FR-812）仍为 missing；本地 rustc 1.100.1（1.100.0 gnullvm 通道 404），
  CI 以 1.100.0 复核。

- **ZCode 4.0 对齐推进：矩阵、GUI 布局、并发执行器、Rust 门禁与 V4 投影（2026-11-30）**：
  T438 新增面级对等矩阵 `docs/matrices/zcode4-ui-parity.md` 与 `zcode4_parity` 契约（4/4）；
  T441 GUI 用 iced `stack` 把 composer 覆盖在会话区底部、正文预留 132px，TUI 保持转写区
  在上／composer 行在下，新增 `zcode4_layout` 3/3，GUI 49/49；资源探针工作集 85.5 MB、
  私有 46 MB、线程 22、句柄 247、空闲 CPU 0.0%，截屏与按键注入因无桌面焦点未取得
  （Check 513 保持 unobserved）。T455 新增并发设计档案与 `whcode-runtime::parallel`
  （作用域线程＋`ConcurrencyGate`，上限 4），MCP 多服务器握手改为有界并行；runtime 5/5、
  mcp 9/9；工作区文件索引改为顶层目录分片并行，`file_index` 3/3（未取得时延测量）。T457 新增
  `whcode-xtask`，迁 `eol`／`docs-style`／`counts`／`i18n-po`／
  `check-actions`（离线）／`adr-limits`／`knowing-first`／`standards-baseline`／
  `traceability`／`workflows` 并新增 `python-inventory` 台账（34 个脚本）；42/42，与 Python
  同输入对照输出与退出码一致；其余 24 个脚本未迁（含 check-actions 的联网模式）。T439 新增
  `whcode-app::projection`（turn 头／用户输入／assistant／工具／交付物／时间线标记）与
  `GET /api/chat/projection`；6/6 与路由测试通过；reasoning／hook／子代理行、WS delta／gap
  与前端切换未完成。上述任务均未勾选（除 T438／T441），Check 511／527／529 保持 missing。

- **DuckDB 2.0.1 全量升级与数据库工具链迁移（2026-11-30，用户指令）**：引擎与 CLI 由
  2.0.0 升至 2.0.1（2026-11-20 bug fix release），`duckdb` crate 与 `libduckdb-sys` 由
  1.20000.0 升至 1.20001.0；7 个 `Cargo.toml` 精确锁定。Windows amd64／arm64 载荷与 CLI
  以 GitHub Release API digest 与本机复算双校验；FTS amd64／arm64 均取得完整包并登记
  （arm64 旧下载不完整记录关闭）。新增不链接 DuckDB 的 `crates/whcode-dev` 承接下载、
  校验与安全解包；传输用系统 curl（ARM64 runner 编译 `ring` 的 C 依赖失败后修正，
  Windows 10+ 自带 curl），删除 `.github/scripts/fetch-duckdb.py`；新增 `seed_fixture` 二进制，
  两个 benchmark 删除 `import duckdb`，`requirements-dev.txt` 与 CI 删除 Python duckdb
  依赖。新增 `test_db_toolchain_no_python` 与 `test_duckdb_version_single_source` 契约。
  本地证据：`doctor` 报 `v2.0.1`、store 201/201、CLI `SELECT version()` 返回 `v2.0.1`、
  schema v6 旧库读取／写入／备份后迁移到 v18；NFR-202（10 万事件）Rust 播种后 RSS 中位
  40.62 MB ≤ 80 MB，压力通道 2 场景 recorded／0 错误；顺带修复
  `measure-memory-pressure.py` 的 `_safe_path` 缺少 `import os` 缺陷。详见
  `artifacts/duckdb-2.0.1-upgrade-2026-11-30.txt`。**CI 回填（2026-11-30）**：
  platform-verification run `46342166493` success（platform-windows／windows-arm64／
  freebsd／measurements）；FreeBSD `store_gate=GO`、engine 与 CLI 均为 `v2.0.1`；CodeQL
  run `46342166440` 三语言 success、0 open。T435—T437 与 Check 507—509 已勾选；
  未取得：回退演练、NetBSD 2.0.1 构建。

- **任务书 v3.1 修订与全局编程要求（2026-11-30，用户指令）**：新增
  `specs/001-whcode-harness/source-whcode-taskbook-v3-rev-2026-11-30.md`，登记五项基线
  变更：DuckDB 引擎与 CLI 升级到 2.0.1（`duckdb` crate `=1.20001.0`；当前仍为 2.0.0，
  升级未实施）；数据库工具链只允许 DuckDB CLI 与 Rust，完全淘汰 Python 数据库工具；
  CodeQL 必选 Rust（工作流现状已覆盖 rust／javascript／actions）；自有 Rust 代码零
  `unsafe`（workspace `forbid`，分层契约测试 6/6 通过，活代码实际 unsafe 为 0）。
  “Rust 禁止 unsafe”同时写入全局编程要求。修订书含实施拆解、验收判据与失效条件；
  TB-01—TB-03 未完成，不得表述为已交付。

- **MCP 信任绑定配置内容（2026-11-29，复审建议）**：信任条目从仅 canonical path 升级为
  path＋`.whcode/mcp.json` 的 SHA-256，清单升级为 `version=2`；配置内容变化（如 `git pull`
  替换上游文件）即视为未信任，需要重新执行 `whcode mcp trust`。`version=1` 条目保留但
  视为未信任，首次 `trust` 自动升级。`trust`／`status` 只读取配置字节计算哈希，不解析
  配置、不启动服务器。
- **PR 复审修正（2026-11-29）**：对 2026-11-28 合并的 #16、#17 做全量复审后的修补：
  `clean.py` 取系统临时目录改用 `tempfile.gettempdir()`，修复 SonarCloud `python:S5443`
  两条 CRITICAL（此前报告误记为已修；PR #18 SonarCloud QG 与 main 重分析 revision
  `17c486a` 确认 S5443 0 条）；MCP 信任清单读取校验
  `version=1` 与 4096 条上限；
  `WHCODE_CONFIG_DIR` 只接受绝对路径（相对路径 fail closed，防止清单随 cwd 落进工作区）；
  MCP／webhook／字体／LSP／shell 配置的字节上限改为读取前查元数据，避免先整文件读入
  再判上限（CWE-502 DoS）；三处 FreeBSD rustup-init 改用 `mktemp` 私有临时名。
  复审记录见 `docs/analysis/2026-11-28-multi-tool-security-scan.md` §4.3。
- **SonarCloud 全项目清零（代码收口，2026-11-29）**：前端 28 处 Promise 显式 `void`／`.catch`；
  8 处回溯型正则改为线性解析（含品牌母版 `HTMLParser`）；2 处浮点等值断言改 `math.isclose`；
  2 处交替分支改无正则段落解析；两处 `curl` 补 `--proto '=https'`；Bearer 测试夹具改为运行时拼接。
  42 条此前 triage 为接受／误报的项在 2026-11-29 按用户指令全部重开并代码级收口：CLI 路径
  `realpath` 规范化与根目录前缀校验、子进程程序名／测试目标名白名单、下载 URL 受信 host、
  `web-smoke` 加载工作区自签证书作信任锚（校验不关闭）、`chat.js` 同源 URL 构造与 origin 校验。
  main 重分析 `3ffac6f` 后全项目 95 条全部 `FIXED`、`resolved=false` 0、WONTFIX／
  False Positive 各 0、Quality Gate OK；合并 PR #22 后 `558a00d` 复核仍 0（见
  `docs/analysis/2026-11-28-multi-tool-security-scan.md` §3.8）。CI 证据：platform-verification
  run `46243548914` success（Windows／ARM64／FreeBSD 硬门禁）、CodeQL run `46243548890`
  success、`check-code-scanning.py` GO。
- **Claude Security 的 ZCode 适配（2026-11-28，用户指令）**：上游 `claude-security` 0.13.1 只支持
  Claude Code 的 Workflow 门面，ZCode 编译器拒绝其 `scan.js`（`export`／`parallel`／`setTimeout`）。
  按其 `scan-inventory`／`scan-researcher`／`scan-verifier` 语义提供 ZCode 原生移植：全局工作流
  `~/.zcode/workflows/claude-security-zcode.dwf.ts` 与用户技能
  `~/.zcode/skills/claude-security-zcode/SKILL.md`，脚本内每批最多 2 个 ask，运行时要求
  `max_concurrency: 2`；报告标注 `claude-security-zcode`，不冒充官方 `verification.status`。
  按“最多 2 个子代理”本次未启动扫描；说明见 `docs/guides/claude-security-zcode.md`。
- **MCP 工作区信任（2026-11-28，CWE-829）**：工作区 `.whcode/mcp.json` 由仓库作者控制，
  其中的服务器命令此前会在每一轮自动连接执行。现改为默认不启动：工作区需在工作区之外的
  用户级清单中显式登记信任（`whcode mcp trust|untrust|status`），清单缺失、损坏或路径
  无法规范化时一律 fail closed；未信任时仍加载配置但只给出可操作告示，不执行任何命令。
  清单位于用户配置目录（Windows `%APPDATA%\whcode\trusted-workspaces.json`，Unix
  `$XDG_CONFIG_HOME/whcode` 或 `~/.config/whcode`），按 canonical path 记录，上限 4096 条。
  新增 `whcode-mcp/src/trust.rs`、`whcode mcp` 子命令与单元测试；决策记录见
  `docs/adr/ADR-104-mcp-workspace-trust.md`（含与批准方案的差异与已知限制）。
- **SonarCloud 全项目分析与 CI／脚本修补（2026-11-28，用户登录后补跑）**：CLI 1.13.1 连接
  SonarCloud（org `freebsd-ask`，项目 `FreeBSD-Ask_whcode`）；既有分析 revision `e039b51`
  覆盖 316 文件、127,613 行，93 条未解决（50 vulnerabilities、35 bugs、8 code smells），
  PR #17 质量门 OK（新代码三项 A、0 条）。8 条已修：`a2-diagnosis` 与 `platform-verification`
  的 `curl | sh` 改用固定版本＋SHA256 校验的 rustup-init；`clean.py` 临时目录扫描跳过符号
  链接；三个表单输入补 `aria-label`。其余 85 条为误报、本地操作者／代理边界或非安全技术债，
  逐类判定见 `docs/analysis/2026-11-28-multi-tool-security-scan.md` §3.7；前端 28 条
  Promise 缺陷登记为技术债。
- **Semgrep 全仓扫描与两处 CI 修补（2026-11-28，用户指令）**：仓库外隔离环境安装
  `semgrep==1.136.0`，548 条规则跑 830 个跟踪文件，首轮 93 条、修补后 90 条。真实问题 3 条已修：
  Dependabot 两个更新项补 7 天冷却期；FreeBSD 发布步骤不再 `curl | sh.rustup.rs`，改为固定
  版本 `rustup-init` 1.29.3（FreeBSD x86_64）＋SHA256 校验后执行。其余 87 条为 INFO 级通用
  建议或经反证的误报；主会话复核另记一条 high：工作区 `.whcode/mcp.json` 每轮自动连接并
  执行其命令、无工作区信任确认（`crates/whcode-app/src/turn.rs:578`），已由本批
  “MCP 工作区信任”条目修复。四工具覆盖与判定见
  `docs/analysis/2026-11-28-multi-tool-security-scan.md`。
- **Mimosa 全量深扫与 triage（2026-11-28，用户指令）**：主密封扫描 250 文件上限之外，按目录补跑
  22 次密封扫描，覆盖工作树内全部 283 个受支持源文件（245 `.rs`、4 `.js`、34 `.py`）；去重后
  64 条唯一发现逐条判定（high 57、medium 6、low 1）。62 条为测试夹具、浏览器同源请求、本地
  操作者 `--config` 路径、常量 URL 与同名符号解析造成的误报；2 条真实问题已修：
  `requirements-dev.txt` 四份依赖改为精确版本加 SHA256 哈希锁（`pip download --require-hashes`
  在 win_amd64 的 cp312／cp313 实跑通过），`AGENTS.md` 删除重复禁令行。报告与逐条反证见
  `docs/analysis/2026-11-28-mimosa-deep-scan-triage.md`；Semgrep 第二意见另在仓库外隔离
  环境完成，结果并入四工具报告。
- **Code Scanning 切换 advanced setup（2026-11-28，用户指令）**：新增
  `.github/workflows/codeql.yml`（`github/codeql-action` v4.39.5 固定 SHA，rust＋javascript，
  `build-mode: none`，`security-extended`），并经 API 关闭 default setup。**威胁模型由
  `remote_and_local` 收窄为 advanced setup 默认的 `remote`（用户批准）**——当日 683 条存量
  告警的 source 全部属本地模型（`temp_dir` 603、`current_dir` 42、`env::var(_os)` 11、
  `entry.path()` 3、文件读取 13、`current_exe` 3、stdin 1 等），该类别在 remote 模型下
  不再产生。**此变化属分析范围收窄，不表述为
  修复**；本地源类别的代码级收口另行推进（见下条）。工作流按语言拆分 matrix、category
  与 default setup 原名一致（`/language:rust` 等）；推送后三语言分析 run `46115541210`
  全部 success，旧告警经新分析自动转 `fixed`（679 closed 全 fixed、0 dismissed），
  `check-code-scanning.py` 报 GO。`check-actions.py` 同步修复：
  `uses:` 正则支持三层路径（`owner/repo/sub@SHA`，此前 `github/codeql-action/init@…`
  整体漏扫）并登记该 action。
- **CodeQL 告警代码级收口（2026-11-28，AGENTS §5.2）**：按官方查询模型逐类修复并保留
  真实防御价值——`..` 字符串清洗（DotDotCheck）覆盖全部 `temp_dir`/`current_dir` 派生的
  测试辅助与生产路径构造（cert/turn/cui_dispatch 等 40+ 文件）；生产入口
  `cancel_dir_from_env`／`profiles_path_from_env`／`local_appdata`／store build.rs 的
  `env::var` 流改为“非法即拒绝/回退静态值”；`entry.path()` 目录遍历三处加遍历项清洗；
  `current_exe`→`Command` 三处改 canonicalize＋允许列表确认（CWE-078）；日志外泄面
  （测试断言/`cargo:warning`/sshd 日志回显）改 bool 化或换行剥离
  （`replace(['\n','\r'], "")`）；MCP/webhook/字体 settings 三个反序列化入口补字节上限
  （CWE-502 DoS 防御）。未取得：`rust/unsafe-deserialization` 在查询侧无 sanitizer 建模
  （官方 GOOD 样例的 `len()` 检查经实测不消除告警，`lsp`/`shell` 已有上限仍被报），
  该类别 source 属本地模型、remote 下不再产生；不追求该规则的告警清零，真实防御以
  大小上限落地。
- **中文检索更正（2026-11-25，T422 复审）**：11-24 曾登记“中文相关度排序未达可用”，
  该结论**错误**，现更正。真实根因是 DuckDB fts 默认 unicode tokenizer 按空白切分，
  无空格中文长句整体成一个 token，故中文子串 0 命中；并非中文不可索引。实测
  `tokenizer='opensearch_standard'` 后中文/ASCII 子串（防火墙、配置、FreeBSD）在无空格
  长句内全部命中且 ranked=true。建索引已显式指定该 tokenizer；迁移 0018 删除旧 meta
  强制以新 tokenizer 重建。回归测试 `fts_chinese_substring_hits_with_opensearch_tokenizer`
  固化该能力。schema v17→v18。
- **FTS 收口（2026-11-24，T422）**：Web `/api/search` 与 CUI `session search` 响应新增
  `ranked` 布尔标记（排序方式对调用方可见，不把子串回退冒充相关度排序）；GUI/TUI facade
  保持原签名。**中文分词实测**：DuckDB fts 默认 tokenizer 对中文整词不切分（含“防火墙”的
  消息 fts 返回 0），`search_messages_ranked` 无命中时回退子串并标 `ranked=false`——中文
  相关度排序未达可用，如实标注。**平台扩展实测**：amd64 已登记；ARM64 两次下载不完整
  （gzip EOF、哈希不同）不登记；FreeBSD 官方 HTTP 404 无扩展——两者回退子串、不阻断构建，
  状态记于 `FTS_UNREGISTERED_REASON` 与 ADR-099。T422 勾选。
- **会话全文检索（2026-11-23，ADR-099／FR-807／T421—T422）**：用户批准 FTS 并明确发行包
  体积不设限。DuckDB `fts` 扩展随包分发（`fetch-duckdb.py` 下载 `.gz`、按 sha256 与字节数
  校验、解压到 `vendor/duckdb/<ver>/<target>/`，离线 `LOAD` 绝对路径）；新增
  `search_messages_ranked`——扩展可用时按 `match_bm25` 排序，否则**回退**子串检索并返回
  `ranked=false`（不报错、不冒充排序）。索引以迁移 0017 的 `fts_index_meta`（schema v17）
  记录 `max(ts)` 与行数，无新消息时零成本跳过重建；该表登记为导出排除（本机派生状态）。
  实测：`fts_available=true`（扩展 46,990,358 字节，`.gz` 14,751,504 字节、sha256
  `d5328ff…`）；store 200 测试通过。**未完成**：四端接线、FreeBSD/ARM64 扩展哈希、中文
  分词质量实测（T422）。
- **上下文组成分解（2026-11-23，ADR-098／FR-806／T419—T420）**：快照 `context` 增
  `breakdown`——`compact_summary` 与 `conversation` 两类之和**严格等于** `estimated_tokens`；
  `tool_schemas` 为默认九件注册表估算并标注近似。**system 提示不落 messages 表**
  （`turn.rs:214` 过滤），不在分解内，`note` 显式标注该缺口，不伪造分类。依据
  `research/zcode-comparison` 的 Context Composition（11 细类/7 粗类）。取证：
  `snapshot_context_breakdown_sums_to_total`（断言等式、tool_schemas>0、无 system 分类）。
- **准入工具清单按步重算（2026-11-23，ADR-097／FR-805／T417—T418）**：turn 内每一步的
  `tools` 此前是 turn 开始时的快照——某 MCP 服务器在步 2 调用失败（`broken`）后，步 3 仍
  发送其全部工具定义，模型会继续调用必然失败的工具。现 `McpManager::tool_manifest` 跳过
  失效服务器并留注记，turn 循环每步重算清单，失效以 system 消息告示一次；内置清单沿用
  turn 快照，不新增主动探测、不做披露分级、不改审批语义。依据 `research/dsh-comparison`
  的跨书交叉（DSH 每步 resolve、ZCode 每请求从 registry 准备）。取证：
  `tool_manifest_skips_broken_servers`、turn 测试 36 通过。
- **A2 根因修复：serve loop 测试线程有序停止（2026-11-22，ADR-096／FR-804／T415—T416）**：
  长期 monitoring 的 A2（`whcode-bin` 测试二进制在 FreeBSD 退出路径 SIGSEGV）根因定位——
  core backtrace 显示崩溃线程 `serve-loop-test` 栈顶在 `libduckdb.so` 的
  `__hash_table<...duckdb::LiteralInfo...>::find`；根因是两个测试基建函数 spawn 无限循环
  `serve_loop` 后丢弃 `JoinHandle`，进程退出时线程仍查询 DuckDB 静态注册表、与静态析构
  竞争。修复：`serve_loop` 增可选 `shutdown`（生产传 `None` 语义不变），
  `TestServer`／`TlsTestServer` 在 `Drop` 中置位并 join。CI 复验（run `45034312153`）：
  `platform-freebsd` success，`156 passed; 0 failed` 后无 SIGSEGV（对照失败 run
  `45028018422` 同 156 passed 后 signal 11）。A2 间歇性，保留 monitoring 观察，不据单次
  绿宣称统计意义上的修复。取证 `artifacts/a2-root-cause-2026-11-22.md`（本地）。
- **审批规则随导出/导入（2026-11-22，ADR-095／FR-803／T413—T414）**：ADR-080 §6 自登记
  缺口收口——`approval_rules` 此前既不在 `EXPORT_TABLES` 也不在 `EXCLUDED_TABLES`，
  备份/迁移会静默丢失审批规则（原本 `deny` 的工具恢复后回落到默认策略，属安全倒退）。
  现纳入导出清单与键列，并新增 `OPTIONAL_TABLES` 兼容机制：旧导出文件缺该表时按无规则
  导入、既有表缺失仍拒绝；不递增导出格式版本、不改 V-106 冲突语义。取证：
  `cargo test -p whcode-store export::` 10 通过（含往返保留规则与旧文件兼容两新测试）。
- **状态快照三字段真实数据（2026-11-22，ADR-094／FR-802／T411—T412）**：
  `contracts/state-snapshot.md` §2 声明的 `context`／`llm`／`runtimes` 三字段此前恒为
  `None`／空 map，代码注释仍标“M3/M8 未实现”（里程碑早已交付）——按“物质—意识”
  条款改为同源派生：`context` 经 `history_messages` 与 `estimate_tokens` 给出预算、
  估算 token 与截断原因；`llm` 从 `events.request_id` 与 `TurnStarted`/`TurnFinished`
  派生请求 ID、状态与耗时；`runtimes` 从 `inventory` × `runtime_state` 派生启用状态与
  能力等级。不改 `build_snapshot` 签名、不新增配置与写操作，四端自动同源（V-207）。
  取证：`cargo test -p whcode-app snapshot::` 4 通过（含新增事件派生测试）；
  Check 489；CI 待回填。

## [0.1.1] — 2026-11-22（四端对等全量对齐＋真实工具链收口）

### 新增

- **应用族剩余 12 面对齐（2026-11-21，ADR-092／FR-800／T405—T408）**：Web 已实现而 GUI
  标“部分”的 12 面按风险分三批收敛——批 1 `view.changes` 由排除正名为显式刷新（`r` 键，
  FR-714 定时器禁令不变）、`spec.next`／`spec.force-advance` 入 GUI 写面白名单；批 2
  runtime 六面入 GUI，新增第 11 视图 `ViewId::Runtime`（键 `-`），`ViewSource` 增
  `runtime_entries`／`runtime_status_view` 读接口（界面刷新 `probe=false`，不启子进程），
  三写命令经门面（install 仅本地 payload 哈希比对，不联网）；批 3 `rules.write`／
  `events.export` 与证书两面入 GUI——证书读面 `TlsStatus` 不含私钥、写面经装配根注入
  `CertPaths`＋`StoreAudit` 委托 `cert::*`（降档确认＋`tls_config_change` 审计），
  **私钥上传保持 Web-only**（避免凭据进入 GUI 输入控件，如实登记为部分覆盖）。
  登记表与受校验矩阵同步翻转，13 套 i18n 补齐，ADR-040 决策 4 修订（GUI 由
  `Excluded` 改为 `Implemented`）。偏离登记：`events.export` 无原生保存对话框依赖，
  改为有界文本＋手动保存（不新增依赖、不触碰 ADR-026／027）。
  取证：四提交（`5f430cb`／`f81440c`／`cf97fe8`／`5a42417`），
  `cargo test --locked --workspace`（跳过 ADR-082 极限用例、66 组全绿）、
  `frontend_parity` 10、`whcode-gui --lib` 43、clippy/fmt 全绿、coherence mid/end 通过；
  CI 结论按 ADR-037 待回填。详见 `artifacts/adr092-implementation-review-2026-11-21.md`。
- **GUI 读面排除理由码收敛（2026-11-21，ADR-091／FR-799／T400—T403）**：
  判定报告 `artifacts/gui-web-parity-assessment-2026-11-21.md` 对 Web 已实现而 GUI
  标“部分”的 16 面逐项核验——9 面硬约束（含 `settings.rules.write`、`view.changes`）
  与 3 面需新增能力维持登记；4 个 Read 面（`events.show`、`spec.validate`、
  `spec.analyze`、`spec.converge`）因被 `gui_read_only_v1`（定义为“GUI 全部写命令”）
  误排除，GUI 状态翻转为已实现。`gui_read_only_v1` 适用范围收窄为 Write／Destructive
  （ADR-032 修订记录）。GUI 新增事件详情（`e` 键／行点击，经 `ViewSource::event_detail`）
  与 Spec 门禁摘要（`v`／`z`／`o`，经 `spec_gate_summary`），文本有界 200 字符、
  失败显式说明、无定时器与常驻线程（FR-714）。十三套 i18n 同键＋PO 同步。
  取证：`cargo test -p whcode-gui --lib`（40 通过）、
  `cargo test -p whcode-tests --test frontend_parity`（10 通过）、Check 484—485；
  CI 结论按 ADR-037 待回填。
- **四端对等全量清零（2026-11-20/21，ADR-089／FR-619—621／T390—T396）**：对等矩阵
  49 格“预留”全部清偿，登记表 `SURFACES` 全表零 `Reserved`（四前端遍历断言），
  “已实现”与“正当排除”两种状态首次覆盖全部能力面。
  A 类接线：`session.switch`／`fork`／`rewind`／`restore`（两段式预览→确认）、
  `session.plan`、`events.show`、`llm.models`、`view.preimages`／`view.coherence`
  ／`view.deliverables` 在 CUI／TUI／GUI／Web 四端落地同一业务语义（TUI 键位
  `s`／`F`／`W`／`V`／`e`／`M`，视图数字键扩至 `9`／`0`；GUI 经 `OpMode`；Web 经
  既有 `/api/*` 路由）。
  B 类交付：SDD 门禁命令面 `spec.next|validate|analyze|converge|force-advance`
  （新模块 `whcode-app::spec`，工作区 `specs/` 产物显式提供门禁输入，FR-313 禁止
  推断；GUI 保持 `gui_read_only_v1` 排除）与运行时管理
  `runtime.status|enable|disable|install`（新模块 `whcode-app::runtime_mgmt`，
  启用状态落 `runtime_state` 表并记审计，新能力 `runtime.manage`；`js`／`bsdshell`
  结构化拒绝；install 只做本地 payload 哈希比对，不联网）。
  TUI／GUI 的 `runtime.*` 按 `six_view_scope` 显式排除，与 `db.*` 本地管理族同口径。
  取证：`cargo test --workspace` 全绿（66 个测试二进制）、`clippy -D warnings` 与
  `fmt --check` 通过、`check_counts`／`traceability` 一致、Check 482—483；platform-verification run 44802221370（head e55c22a）与 CodeQL 修复批 run
  44815872609（head 3549cdb）success，Code Scanning 0 条 open（2026-11-21 复核）。
- **TUI 对话流（2026-11-18，ADR-087／FR-796，用户指令“先把 UI 做好”）**：`ViewId::Chat`
  视图从占位升级为真对话界面——Composer 单行输入（`i` 进入、`P` 换剖面、Enter 提交）、
  turn 后台线程执行（每 turn 一个、无常驻），流式 delta 原位追加渲染，工具卡由
  `TurnSignal` 经 `tool_call::describe` 渲染（无信号即无卡，不伪造），Esc 以**预生成的
  确定性 request_id** 取消，历史经 `conversation_tail` 回放（进入视图与下一次提交前），
  收口后保留转写在屏（与 GUI“收口即刷新”的差异如实登记）。执行器面：`LlmExecutor` 增
  `run_streaming`（默认回落 `run`），装配根 `TuiLlmExecutor` 双口径实现（同步键位 +
  `Arc<dyn ChatExecutor>`）；审批闸门 `tui-local` 且 approvals None——写类工具按
  `approval_unavailable` 结构化失败（GUI 交互审批卡的 TUI 化另批）。i18n 21 键×十三目录
  同批＋PO 同步。测试：TUI 79 项（新增 4：有界缓冲、四类门控、scripted 流式转写、
  scripted 取消）、workspace 1137 项全绿；验证链与 coherence pre（反例 0）全绿。已知
  限制与真模型复审触发见 ADR-087（真实供应商工具卡依赖 P0 解码修复，
  `artifacts/fieldtest-2026-11-17.md`）。

### 变更

- **DB 连接线程预算收敛（2026-11-22，ADR-093／FR-801／T409—T410）**：ADR-042 遗留的
  GUI 空闲线程缺口（28 > FR-712 预算 24）按 A′ 路径闭合——DuckDB 连接的 `threads`／
  `async_threads` 默认由 `min(4, 核数)` 收敛为 1；`resources::thread_budget` 与
  runtime worker 并发不变；用户显式 `db.threads` 仍透传。同夹具实测：线程 28→22、
  句柄 251→245、RSS 81.9→81.3 MB、空闲 CPU 0.0%；吞吐中位 4123.3→4194.0 条/秒
  （≥2000，差异 1.7% 在噪声带内，不宣称提速）。Check 488；单机样本不构成预算冻结
  （R-12），CI 按 ADR-037 待复核。证据 `artifacts/adr093-db-thread-verification-2026-11-22.md`。
- **GUI 探测脚本支持非交互会话取资源证据（2026-11-21，ADR-027 修订记录）**：
  `gui-probe.py` 新增 `--resources-only`——ADR-027 预算判据（RSS／私有／线程／句柄／CPU）
  与像素无关，但原脚本在无桌面直流访问权时会因 `ImageGrab` 报 `screen grab failed`
  在首帧中断，连带丢失资源证据。新开关下只取资源与按键证据，像素／主题色值断言显式
  `theme_cycle.skipped = true`（不冒充通过），失败判据降为“起得来、采到样本”（零样本
  仍判失败）。**默认路径不变**（不传开关即原完整模式），CI `desktop` job 行为不受影响。
  取证：本机 release 复测第 11 视图构建——RSS 81.9 MB（≤96）、私有 46.9 MB（≤80）、
  线程 **28**（>24，ADR-042 方案 A 后存量缺口，四批新增未引入增长）、句柄 251
  （≤256，余量 5 登记观察）、空闲 CPU 0.0%（≤0.2%）；标题 `Sessions (1/11)` 确认第 11
  视图生效。证据 `artifacts/gui-run-2026-11-21/`；CI 结论按 ADR-037 待回填。
- **Anthropic／Gemini tools 参数格式转换（2026-11-21，ADR-088 修订／FR-797／T404）**：
  收口 ADR-088 已知限制 2。turn 侧 OpenAI 形状工具清单仍为单一事实源；协议层新增
  `anthropic_tools`（转 `input_schema`）与 `gemini_tools`（转 `functionDeclarations`），
  缺 `function.name` 显式拒绝，不静默丢弃、不伪造空声明；OpenAI／Ollama／Cohere
  行为零变化。取证：`cargo test -p whcode-llm --lib`（74 通过，新增 4 用例）。
  边界：无 Anthropic／Gemini 真实凭据与端点，仅单元级取证，不冒充平台结论（ADR-088
  复审触发 2 保持有效）。Check 486；CI 结论按 ADR-037 待回填。
- **字段测试：真实供应商工具调用链路断裂（2026-11-17/18，P0 发现）**：接 SenseNova 真跑字段测试（沙盒样例库，`local/fieldtest/` 不入库）：需要工具的任务在 `finish_reason=tool_calls` 下**事件流无任何 ToolCall、正文为空、turn 静默按 `model_finished` 终止**；纯文本对照任务完全健康。根因＝协议解码器只读 `delta.content`、不读 `tool_calls`/`tool_use`/`functionCall` 帧，请求侧也无 `role:tool`/`tool_result` 回传装配（`protocols.rs:139` 自认随 P0-2 扩展）；既有工具执行 Check 全部走桩剧本，桩绿≠真通。缺口清单与修复面见 `artifacts/fieldtest-2026-11-17.md`。

### 修复

- **资源测量脚本的两处本地失配（2026-11-21，ADR-027／资源铁律 X6 复核中发现）**：
  ① 测试可执行文件在 `target/<profile>/build/<pkg>/<hash>/out/` 布局下落盘时，
  `compute_executable` 只在 `deps/` 下 glob，本地误报“构建失败：未产出测试可执行文件”；
  ② 该布局下 `duckdb.dll` 与 exe 不同目录，子进程缺 PATH 会以 `0xC0000135` 瞬退——
  脚本采到 2 个样本后按 2.3 MB 记账，**接近零样本误判**（判据要求零样本不等于达标）。
  两处分别加查找回退与前置 `target/debug` 到 PATH（常规 `deps/` 布局行为不变，CI 调用面未改）。
  复现证据：`--test extreme_scale`（1M 事件）峰值 RSS **244.2 MB**（预算 512 MB）、
  样本 14289、wall 720.7 s、退出码 0（X2—X5 断言同轮全过），报告
  `artifacts/resource-report-2026-11-21.json`。**权威口径仍是 ADR-082 每周专项**，
  本地一次复现不替代 CI 周运行（ADR-037）。
- **Code Scanning：21 条 `rust/cleartext-logging` 清零（2026-11-21）**：CodeQL 以命名
  启发式判定敏感来源，测试断言消息里插值 `err.message`（证书／会话派生值）被判为
  “把派生值写入日志”。按 §5.2 口径改为静态文案（断言只写固定说明，诊断需要值时
  先降为 bool）；涉及 `whcode-app::cert`、`whcode-llm::http::tls`、
  `whcode-bin::cert_probe`、`whcode-bin::cui_dispatch` 四处测试。生产逻辑未改。
  告警创建于 2026-11-20T15:45（前一批推送的 CodeQL 分析），本批修复后由重新分析消除。
- **两个测试从未运行（2026-11-21）**：`whcode-app/src/turn.rs` 的
  `plan_mode_activation_records_state_and_injects_guidance_next_turn` 与
  `whcode-web/src/api.rs` 的 `plan_route_reports_state_and_user_toggle` 在插入新测试
  时丢失 `#[test]` 属性、文档注释错位到相邻函数上（编译器只报 dead_code，本地
  全绿掩盖了覆盖缺口）。补回属性、把注释归位，两个用例均通过。
- **测试夹具 schema 落后（2026-11-21）**：T389 给 `messages` 增两列后，
  `whcode-cui::TEST_MIGRATIONS`、`test_json_envelope`、`test_tui_cui_parity`、
  `test_web_security_defaults` 与 Web 两处 `TEST_MIGRATIONS` 仍停在 0006／0015，
  任何触达 `messages_page` 的读取路径报
  `Referenced column "tool_call_id" not found`。统一补齐到 0016（夹具与 store
  查询同构，不改查询）。
- **Web spec 路由用例互踩临时目录（2026-11-21）**：`spec_gate_routes_validate_and_advance`
  使用固定临时目录名，全量并行时被他进程清理导致 `passed=false`；改按
  pid＋序号命名，单独跑与全量跑结果一致。

- **多提交推送被误判为纯文档（2026-11-17）**：`platform-verification.yml` 的 `triage`
  用 `git diff HEAD~1 HEAD` 判定，只看得到**最后一次提交**；一次推送若前面是代码、末条是
  文档，整次推送会被判成纯文档，平台矩阵、覆盖率复测与 Code Scanning 全部 skipped——
  run `44091664605`（`2008bfa`＋`7694774`，6 个文件含 4 个 `crates/whcode-store/**`）实测
  `docs_only=true（改动文件数 2）`。改为以 `github.event.before`…`HEAD` 的整段推送范围
  判定；浅克隆下补取基线提交，仍不可达则按代码处理（宁严不宽）。本地对两个基线复算
  （`7a7c8dc`→false／6 文件、`2008bfa`→true／2 文件）确认新旧口径的差异，`check-workflows.py`
  通过。

- **覆盖率试点被新模块拉回线下（2026-11-17，store 89.72%→90.28%）**：新增的
  `whcode-store::coherence` 与配套存储代码上线后，dispatch run `44084818854`（`7a7c8dc`）的
  coverage-pilot 判红：store 9839/10966＝**89.72%**（阈值 90%，app 为 90.33%）。按 Check 448
  的口径处置——**不改阈值、不加豁免**，补测可达分支 16 项：`preimage::record`／`list` 的
  输入校验与单文件上限、`backup` 的迁移前提示文案与库文件缺失时不备份、`monitor` 的写者
  队列容量读取、`coherence` 的库内枚举漂移解析与反例结论往返。duckdb 错误闭包与乐观锁
  竞争分支仍不可达，未用伪造手段凑数。本地复跑 `check-coverage.py`：app 15620/17292＝
  90.33%、store 10102/11190＝**90.28%**，`coverage: OK`。

- **融洽性 pre 在 CI 上的两次误报（2026-11-17，`2b6cf2b`／`278e5d6`）**：`COH-H-01` 起初
  委托 `check-eol.py`，把 CI 平台 job 就地重写的 `artifacts/ssh-acceptance/*.txt`（CRLF）
  判成仓库卫生违规；改为只查跟踪文件后，又因读工作树字节，在“已入库文件被运行期改写”
  时误判、在本机文件缺失时漏判。最终判定对象收敛为**提交内容**：行尾取
  `git ls-files --eol` 的 `i/` 字段，BOM 读工作树或索引 blob，二进制跳过；
  `COH-M1-04` 的反例同时并入报告的反例集合。两轮均由推送后的 CI 实测发现（run
  `44039390105`、`44044362165`），修复后 run `44048114932` 的 pre 步骤 success。

### 变更

- **规则权威层级（2026-11-17，ADR-086，用户指令）**：确立 L0 公理最高（`axioms.toml` 与
  `axiom-system.md` 的 45 条目录）→ L1 规则正文（spec／ADR／guides 条款与脚本）→ L2
  `AGENTS.md` 入口与目录 → L3 软件工程理论（process／philosophy／标准基线：哲学与方法论，
  不直接裁定仓库事实）。条款与公理冲突时以公理为准并修订条款；新增硬约束必须归入公理或
  在公理表登记。`AGENTS.md` 头部、`axiom-system.md` §0.1、`coherence-audit.md` §1 与
  ADR-086 四处声明一致，由新公理 `COH-M1-06`（`direct:authority_layers`）在 `pre` 阶段
  判定；新增 Task T375 与 Check 471。

- **形式化融洽性审计与三阶段充分性计算（2026-11-17，FR-795／ADR-085）**：把规则体系视为形式
  理论 Γ、仓库现状视为模型 M，对可判定片段逐条计算 `M ⊨ γ`——
  ① 仓库层：公理表 `specs/001-whcode-harness/coherence/axioms.toml`（45 条：A1—A9／R1—R8
  片段＋七条缺口）、求值器 `.github/scripts/coherence.py`（direct／delegate／registered 三型，
  `pre` 阻断、`mid`／`end` 记录，`--independent` 反向路径、`--ledger-check`、`--selftest`）、
  反例台账 `coherence/counterexamples.md`（七条，含五条存量债务）；`pre` 进入 AGENTS 验证链、
  process G0／G3／G4 判据与 `platform-verification.yml` 的 docs-gates 及 windows 步骤；
  ② 产品层：`whcode-domain::coherence` 纯求值器（10 条规则，结论只覆盖可判定片段）、迁移
  0015 `coherence_runs`（反例明细 VARIANT）、app 服务 `audit`／`audit_session`／`preflight`、
  turn 三相位（计划模式退出前 `pre` 阻断 `sufficiency_incomplete`、每 8 轮 `mid`、收口
  `end`）、Web `GET /api/coherence` 与登记表 `view.coherence`（CUI 排除、TUI／GUI 预留）。
  新增 Task T371—T374 与 Check 467—470；同批修复 Check 316 正文丢失（按其原始提交恢复）。
  配套指南 `docs/guides/coherence-audit.md`（三阶段协议与台账纪律）与
  `docs/guides/axiom-system.md`（45 条公理目录与充分性方法）互补，编号与组名同名不同义。

- **公理体系与充分性审计指南（2026-11-17，用户批准）**：新增 `docs/guides/axiom-system.md`，
  把 AGENTS、spec、ADR 与工具链的可判定规则重构为 45 条公理、7 条推理规则与 6 条元定理，
  给出判定程序索引、充分性计算方法与当前快照；与 `coherence.py` 的可执行子集互补，
  编号以 `COH-` 前缀区分。同批把审计的七条缺口并入该求值器公理表（索引、作用域、降级、
  样本、判据充分、极性、资源预算），该批次随一致性求值器入账。

- **FreeBSD 安装验证记录命名修正（2026-11-17，Check 464 取证反推）**：`package-freebsd.sh` 的记录首部
  原写目录名（`whcode-<v>-freebsd-amd64`），与 `check-release.py --record` 的“记录名等于归档
  文件名”口径不符，导致发布校验对 FreeBSD 包恒红；现按 Windows 侧 `zip_path.name` 口径写
  `whcode-<v>-freebsd-amd64.tar.gz`。

- **学习捕获与干预台账（2026-11-17，P2.4／FR-794／ADR-084）**：`findings` 增加复发归因
  字段（`pattern`／`recurrence_count`／`dismiss_reason`）——复发登记是显式动作（仅 `fixed`
  可登记），`dismissed` 必须带封闭原因码；新表 `interventions` 以四要件登记改进，结论由
  复发计数自动判定（人工不得自证有效）；台账视图由三节扩为四节（待办／交付物／发现／
  干预），TUI／GUI／Web 同源；schema v14 迁移与十三套 i18n 键同批。

- **主题与工作区配置更名（2026-11-17 用户指令）**：主题 `zcode-day`／`zcode-night` 更名
  `whcode-day`／`whcode-night`（冻结色值逐值不变，默认主题为 `whcode-night`）；工作区配置
  目录 `.zcode/` 更名 `.whcode/`——`skills/`、`mcp.json`、`lsp.json`、`shell.json`、
  `webhooks.json` 五处路径只改名，schema 与上限不变；既有 `.zcode/*` 配置需手动迁移。

- **更名收口补正与台账加固（2026-11-17，融洽性审计）**：Web `crates/whcode-web/frontend/styles.css`
  的选择器更名与十三套 i18n 文案值（`.zcode/` → `.whcode/`）此前只落在工作树、未进提交——
  提交树上 Web 主题契约测试必红而台账记为全绿；本次两者对齐，内部常量 `theme_tokens::ZCODE`
  更名 `WHCODE`，并新增 `whcode-domain` 值层守卫测试（任何语言的文案出现旧配置目录名即失败）。
  台账侧：`checklist.md` 的追溯缺口登记节移回文件末（其后的 88 条 Check 原被 traceability 的
  节尾匹配吞出审计范围，检查点计数 376≠465）；重复的第七层标题重编号为第八层，组织行同步；
  已完成任务 T366 由新增 Check 465 补齐验收引用。门禁侧：`traceability.py` 的 FR/任务覆盖只认
  Check 条目（不再被复核记录叙述行满足），并新增“缺口节内不得出现 Check”不变量；
  `check_counts.py` 新增反向覆盖判据（已完成任务必须被至少一个 Check 引用）。
  依据：ADR-053／054／057／070／078／079 同日修订记录。

- **FreeBSD 发布包（2026-11-17 用户批准，ADR-083）**：Release 资产在两平台 zip 之外新增
  `whcode-<版本>-freebsd-amd64.tar.gz`＋`.sha256`（内含 `whcode`、`libduckdb.so*`、文档与
  字体许可，RPATH=$ORIGIN 同目录运行）。发布构建在 FreeBSD 15 VM（vmactions，与平台证据
  通道同源）内完成：rustup 1.100.0、DuckDB 2.0.0 源码构建、仓库外安装验证三条命令与
  TUI/Web 冒烟；release job 六件资产数量断言与 `check-release.py --arch freebsd-amd64`
  交叉校验通过才上传。FreeBSD 仍不作验收结论，性能分位数未取得（perf 通道仅 Windows）；
  首个包实跑证据待回填（Check 464）。
- **README 收敛为中英两套（2026-11-17 用户指令）**：删除 `README.zh-TW`／`ja`／`ko`／`ru`／
  `fr`／`es`／`de`／`ar`／`hi`／`ur`／`bn` 十一份译文，保留 `README.md`（简体中文）与
  `README.en.md`（英文），两份的语言导航同步收敛。**界面十三套语言目录不受影响**——
  ADR-062／FR-766 的十三套内建目录与 RTL 交付口径不变，本条只收敛仓库入口文档；
  `test_layout` 的 `README.<locale>.md` 前缀白名单保留，供将来按需增补。
  `docs/guides/repository-layout.md` 与 `docs/guides/release-checklist.md` §1 判据
  （README 版本行计数 13→2）同步修改。译文全文保留在 git 历史（`v0.1.0` 标签内可查）。

## [0.1.0] — 2026-11-16（正式发布；M0 工程侧基线）

### 变更

- **CI 加速与证据节奏（T362—T366，P7.4，FR-793，ADR-082，2026-11-16 用户批准）**：
  一次 push 的关键路径是 FreeBSD VM（39.8 分钟），同时每个 Windows job 每轮重下
  llvm-mingw（191 MB）与 DuckDB 载荷、`target/` 全冷编译，被新提交取代的运行仍跑完整
  矩阵。五项改动：① 顶层 `concurrency`（group 含 workflow／ref／event，仅 push／PR
  取消），被取消的运行不算绿、不得作证据；② `actions/cache` v6.1.0 三处**有界**缓存
  （工具链归档、DuckDB 载荷、Cargo registry），键绑定固定版本与
  `Cargo.lock`＋`rust-toolchain.toml`，SHA256／字节数校验逐次照跑——`target` 缓存首轮
  实测 2.70 GB／2.30 GB，按自设的“单键 >2 GB 即撤回”当日撤回（ADR-082 §4／§5）；③ `extreme_scale`
  移出 windows／ARM64／FreeBSD 三条通道的推送路径（`--skip`），改由每周 schedule 与
  dispatch(`extreme=true`) 的专项 job 覆盖 amd64＋ARM64——实测该套件占 Windows 测试
  运行时间 78%（8.78／11.3 分钟）；④ 纯文档推送走 `triage`＋`docs-gates`（十项文档
  门禁），不重建五平台产物；⑤ NetBSD 移出 push，改为 schedule／dispatch(`netbsd=true`)
  专项；FreeBSD／NetBSD 的 VM 进度行加 UTC 时间戳以便拆解阶段耗时。判据不降级：唯一
  验收目标、FreeBSD 硬门禁、Code Scanning 零告警与全部预算口径不变；缓存省时不足
  （<2 分钟）或单键 >2 GB 即撤回（ADR-082 §5）。
- **内存压力通道（T360—T361，P7.3，FR-792，ADR-025 修订，2026-11-16）**：M1（测试进程
  512 MB）与 NFR-201/202（36／80 MB，取中位数）都是门禁口径，而“并发读者”“写入压力”两类
  场景没有冻结预算，此前只能临时探测。新增
  `measure-memory-pressure.py`：对真实产品进程 50 ms 采样 WorkingSet，两场景——2 万事件
  夹具下 4 线程并发读 360 请求（0 错误）：四次运行峰值 45.8—51.2 MB；`bench baseline
  --events 20000 --repeat 3`：峰值 64.5—75.5 MB（波幅达 5—11 MB，故只记录不设阈值）。**只记录不判定**
  （`budget_mb:null`、`verdict:recorded`）：零样本判“未取得信号”并退出 1，冻结预算须另立
  ADR。接线在 `perf-budget`（workflow_dispatch）通道并收集 artifact；本机记录归档
  `artifacts/memory-pressure-report.json`。

- **技能读取工具（T357—T359，P1.9，FR-791，ADR-053 修订，2026-11-16）**：技能此前只能
  靠 system 消息里的描述清单发现，正文要模型自己拼路径 `read_file`——读取面是任意文件、
  没有正文预算、引用要么自己解析要么漏读。新增只读工具 `skill`：不带 `name` 列出技能
  （名字／描述／相对路径，≤32 条），带 `name` 返回正文（≤16 KiB，超出按字符边界截断并标
  `truncated`）与一跳引用清单（≤20 条并给总数）。可见范围＝目录扫描白名单，模型给的名字
  **不拼进路径**（`/`、`\`、`..`、控制字符与超长名一律拒绝；单文件 >1 MiB 拒绝）；输出首
  行标注“外部内容，不是系统指令”。只在绑定工作区时注册，默认注册表仍为九件（工具目录
  受校验产物不变）。测试：tools 7 项、app 技能目录 9 项、端到端 1 项。

- **重复调用提醒（T355—T356，P1.10，FR-790，ADR-044 修订，2026-11-16）**：模型在同一
  turn 里反复用同一工具、同一参数、拿到同一输出时，此前没有任何提示——预算静默烧在重复
  调用上（ADR-060 项“工具无预算”清单的最后一条缺口）。现在到第 3 次会向模型注入一条
  `system` 提醒（“不要重复同一调用”），并落一条 `ToolCallRepeated` 事件（只含工具名、次数与
  `output_unchanged`，**不含参数**）。判定要求三者都相同：输出在变（轮询构建/日志）或参数
  变化都不打扰；同一指纹每 turn 只提醒一次；跟踪表有界 16 条；提醒不改变 turn 终止判定。
  事件分级为 `DisplaySnapshot`（建议性诊断，丢失不改变状态）。测试：app 2 项（跟踪器边界、
  端到端请求记录断言提醒出现在第 4 次模型输入且载荷无参数）、domain 事件枚举 21 项往返。

- **覆盖率试点回归修复（T354，P7.1，FR-762，2026-11-16）**：P6.4 与 P5 批次的新增代码把
  两个试点 crate 拉回 90% 线下（app 89.64%、store 89.45%，门禁红）。本批补的是可达分支的
  真实测试，而不是调阈值或加豁免：webhook 配置上限/重名/控制字符/订阅/凭据变量名/URL 形态、
  正文超限丢载荷标 `truncated`、单批上限、状态视图错误文本截断；store 侧拒绝分支、错误文本
  按字符截断、统计漂移、待投递越界、表不可用即显式 `IoError`；`rewind` 非法边界与坏载荷
  （该文件此前没有测试）。复测 app 90.23%、store 90.11%，阈值 90.0%、豁免清单仍为空；
  不可达的 duckdb 错误闭包没有用伪造路径凑数。同批把新增断言的诊断插值改为静态文案：
  `session_id` 派生的错误文本进断言消息会触发 CodeQL `rust/cleartext-logging`
  （#72—#74），改为静态文案后由重分析消除。证据：`artifacts/coverage-phase3-2026-11-16.json`。

- **M1 校准收口：`temp_directory` 溢写路径（T352—T353，ADR-012 退出条件②，2026-11-16）**：
  ADR-012 的退出条件只剩第②条（记录 `temp_directory` 配置/可写性/磁盘余量并验证溢写路径）
  未收口，`memory_limit=192MB` 一直只是“未复现失败”的过渡基线。新增
  `memory_limit_spill_path_experiment`（`#[ignore]` 记录器）：96MB 上限下对约 200 MB 数据
  外排序，轮询溢写目录峰值——**峰值 9,043,968 字节 / 8 个文件**，结果行数与源表一致，
  溢写路径就此有了直接证据。同批把两类异常条件也测了：目录不存在时 DuckDB 会自动创建
  （当成失败会误判），`temp_directory` 指向文件时查询失败并给出
  `IO Error: Failed to create directory ...`（溢写失败不静默）。退出条件①③④ 已于
  2026-11-03 收口，⑤ 已判“保持 192MB”，故 ADR-012 状态转为**冻结（M1 校准完成）**，
  失效边界不变：单条 1 MiB 载荷在 192MB 下第 312 条附近触界，批次行数 × 单条载荷须 ≤
  缓冲余量。证据：`artifacts/memory-limit-spill-experiment.json`。

- **ACP automation-only 服务端（T348—T351，P6.3，FR-789，ADR-081，2026-11-16）**：编辑器与
  自动化客户端现在可以经 Agent Client Protocol v1（stdio JSON-RPC）驱动本仓：
  `whcode acp serve [--provider NAME]`。能力面是最小集并显式声明 automation-only
  （`loadSession:false`、prompt 仅 text、`session/request_permission` **永不发出**）——
  无人值守不等于绕过审批：工具审批由“非交互配置＋shell 默认拒绝种子＋`approval_rules`
  规则表”决策，规则为 `ask` 时 `approval_unavailable` 失败（审计在案），想要放行走既有
  规则面。`mcpServers` 客户端注入直接拒绝（提示注入面）；cwd 必须与绑定工作区一致。
  `session/prompt` 阻塞至终态，工具信号实时映射 `tool_call`／`tool_call_update`，正文终态后
  一次送达；`stopReason` 只用一手确认过的 `cancelled`／`end_turn`，精确终止原因经 `_meta`
  透传。不做 session/load、fs/terminal 能力、MCP 能力与逐块流式（均登记为非目标）。测试：
  `cargo test -p whcode-bin --bin whcode acp` 7 项（解析、能力、映射、两条端到端、审批口径）。

- **台账视图的 Web 面（T347，P2.2b 余项，FR-787，2026-11-15）**：上一批交付台账视图时，Web 面
  只能登记为预留。新增 `GET /api/ledger?session=`：与 TUI／GUI 同源聚合待办、交付物与发现
  三节并给出计数；单节失败把错误放进 `errors` 而其余两节照常返回，三节全因会话不存在失败时
  合并成 404，空会话是三个 0 且无 `errors`——“查不到”与“没有”可区分。同时把
  `list_session_findings` 的“会话不存在”从空列表改成 `not_found`（与待办、交付物同口径），
  否则 Web 侧无法分辨两种空。测试：web 1 项＋app 5 项。

- **GUI 内容检索入口（T319，P3.3 收尾，FR-780，2026-11-15）**：会话内容检索此前只有 CUI 与
  Web 入口，GUI 侧栏一直登记为预留。现在侧栏多了一个检索框：输入关键词回车，命中按最新优先
  列出（`[会话] 角色 片段`，≤20 条）。数据来自与 CUI／Web 同一条应用命令（界面层不自行查库，
  数据源默认显式 `not_supported`）；非法词、空词与数据源错误都直接可见，不把错误画成
  “无命中”。turn 运行期间沿用既有冻结门，检索消息不触库。`session.search` 四端状态：
  CUI／GUI／Web 已实现、TUI 不提供（侧栏检索语义属 GUI/Web）。测试：GUI 1 项＋bin 1 项。

- **出站 webhook 幂等投递（T343—T346，P6.4，FR-788，ADR-079，2026-11-15）**：此前没有任何
  出站通知面，外部系统只能轮询；而“尽力而为”的 webhook 会重复触发下游副作用。新增
  `.zcode/webhooks.json`（显式 opt-in，未配置即零请求）与 `whcode webhook status`／
  `webhook deliver`：幂等键 `<endpoint>:<event_id>` 落在 `webhook_deliveries`（schema v13），
  认领冲突即跳过，**同一条命令重复执行不会重复投递**。状态三态 `claimed`／`delivered`／
  `failed`；408／429／5xx 与传输失败按 `max_attempts`（1—5）有限重试，其余 4xx 判永久失败
  一次到底。载荷只带白名单字段并过 `redacted` 级脱敏（与导出同口径），正文 ≤32 KiB。
  明文 http 只允许回环主机；凭据只写环境变量名，装配根按次求值、缺失即不发无鉴权请求。
  不跟随重定向；响应正文读 1 KiB 后丢弃。不做入站 webhook、不做常驻投递循环、不做 HMAC
  签名（均登记为非目标与已知限制）。测试：store 7 项＋app 6 项＋llm 4 项（含回环往返与
  `Idempotency-Key` 头）＋bin 3 项。

- **台账视图（T340—T342，P2.2b，FR-787，ADR-080，2026-11-15）**：发现台账上一批只做到库与
  命令层（T337—T339），评审在界面里看不到。TUI 与原生 GUI 新增第八个视图“台账”
  （切换键 `8`）：待办（`TodoUpdated` 最近快照）、交付物（`DeliverablePresented` 聚合）与
  发现（`findings` 按会话过滤）三节合成一个只读列表，行格式“节 状态 正文”，节名走十三个
  语言目录（缺译时显式退回机器名，不猜译文）。三节各自有界（待办 ≤50、交付物 ≤200、
  发现 ≤20）；任一来源失败把错误写进摘要行，未选择会话时只给显式注记——不把“查不到”
  画成“没有”。CUI 无视图面；Web 台账面是预留（T347），surface 登记里如实标预留而不是已实现。
  同批修了两处既有回归：TUI 夹具缺新视图分支（穷尽匹配编译失败）、迁移前备份测试只把库回退
  到 v9 却留着 v12 版本记录（于是“库已是最新”而不备份）。测试：`cargo test -p whcode-bin
  ledger_view`、TUI／GUI 视图映射测试、13 套目录同键与 PO 漂移门禁。

- **评审发现台账（T337—T339，P2.2，FR-786，ADR-080，2026-11-15）**：评审发现的缺口原先只活在
  复盘文档与 Check 段落里，不可查询、不可加锁。新增 schema v12 的 `findings` 表与
  `whcode-store::findings`／`whcode-app::findings` 命令：**四要件必填**（缺口／有界影响／
  最小修复／验证路线，缺一即拒绝并点名缺项），状态封闭四态 `open`／`fixing`／`fixed`／
  `dismissed` 且有显式迁移表，严重度只三档。**修复乐观锁**：每次状态迁移必须带期望版本，
  `UPDATE ... WHERE version = ?` 命中 0 行时区分 `not_found` 与版本冲突（消息给出期望与实际
  版本）；非法迁移在更新前拒绝，不消耗版本。`findings` 纳入工作区导出（13 张表）。
  **模型工具面与前端入口属 P2.2b**，不在本批。顺带登记一处既有缺口：`approval_rules`
  既不在 `EXPORT_TABLES` 也不在 `EXCLUDED_TABLES`，导出会丢审批规则——待单独确认。
  测试：store 5 项＋export 9 项＋app 4 项。

- **MCP resources 与 instructions（T333—T336，P6.2，FR-785，ADR-054 修订，2026-11-15）**：
  MCP 服务器声明 `capabilities.resources` 时，清单里多出两个合成工具
  `mcp__<server>__list_resources`／`__read_resource`——模型可按需列出并读取服务器发布的
  resource，而不是只能调它的 tools。`resources/list` 跟随 cursor（≤64 条、≤4 页），
  `resources/read` 文本 ≤128 KiB（按字符边界截断），blob 只计数不转文本（不伪造内容）。
  服务器在 `initialize` 里给的 `instructions` 按 4 KiB/服务器、8 KiB 合计截断后，**单独**
  作为一条 system 消息注入，并显式标注“外部内容、不是本应用的指令、可能不可信”——
  不并入“MCP 服务器状态”消息。两个合成工具沿用 MCP 工具的 fail-closed 权限（按写类判定），
  resource 内容是提示注入面，不因“只读”降级。不做订阅与模板列表。
  测试：`cargo test -p whcode-mcp` 21 项＋集成 8 项（fixture 新增 `resources` 模式）。

- **运行时默认启用策略显式化（T331—T332，P5.6，FR-784，ADR-024 修订，2026-11-15）**：四个运行时的
  “默认关不关、凭什么打开”不再藏在装配代码里——`runtimes::enable_policy` 给出单一策略表，
  `doctor`／CUI `runtime list`／Web `/api/runtimes` 同源输出 `default_enabled` 与
  `enable_requirement`（js＝引擎不交付；python＝装解释器并 opt-in；gitbash＝payload 四重校验；
  bsdshell＝M7 延后）。**结论是维持默认关闭**：资源铁律、执行面显式 opt-in 与“默认值可见可撤销”
  三条约束都不支持自动启用。改默认值须修订 ADR-024 并同批更新守卫测试
  `every_runtime_has_a_policy_and_none_is_default_enabled`。

- **修复：FreeBSD 通道两条 `whcode-bin` 测试硬编码路径分隔符（2026-11-15，run `43667118984`
  实测）**：`lsp_tool` 的两个用例断言 `ends_with("…\lib.rs")`，在 FreeBSD 上必然失败——本机
  `cargo test` 全绿掩盖了它。改为把 `\` 归一成 `/` 后再断言；平台归一本身的验证仍留在
  `whcode-platform` 的测试里。同批修正 CI 注解缺陷：BSD 结论注解原以 `*-store.txt` 通配读取，
  会把仓库里入库的旧平台证据（`netbsd-store.txt`）也读进来，让 freebsd job 出现与本轮无关的
  “features.h NO-GO” 注解（本轮 `freebsd-store.txt` 实为 GO）——改为只读 `${platform}-*.txt`。

- **LSP 四查询的模型工具面（T327—T330，P5.3b，FR-783，ADR-078，2026-11-15）**：四个只读工具
  `lsp_definition`／`lsp_references`／`lsp_hover`／`lsp_diagnostics` 让模型直接查“符号在哪
  定义、谁在引用、悬停说明、文件诊断”。位置参数对外是 **1 基**（`0` 显式拒绝），进执行器前转
  0 基；诊断只需文件；空结果给可操作说明（“未找到定义（服务器返回 0 处）…”）而不是静默空；
  截断在正文标注。工具只读、无需审批——服务器命令与参数来自 `.zcode/lsp.json`，模型不能指定，
  这与 shell 的审批面本质不同。执行器经 `LspQueryExecutor` 注入（`whcode-tools` 不依赖
  `whcode-lsp`）；未配置服务器不注册四工具，坏配置在装配期显式失败；URI 经百分号解码与
  `whcode_platform::paths::display_path_from_uri` 归一为本机路径。
  测试：tools 7 项、bin 3 项、app 251 项；注册表组合九件＋可选 shell＋四个 LSP 无冲突。

- **修复：`taskkill /T` 在整树终止途中子进程自行退出时报假失败（2026-11-15，ARM64 runner
  实测）**：`whcode-platform` run `43659677134` 的 `platform-windows-arm64` 在
  `configured_child_is_terminable_and_leaves_no_residue` 上红——`taskkill /T /F` 先杀父进程，
  期间某子进程自行退出，taskkill 以 255 报 “There is no running instance of the task.”。
  目标已不存在即已是目标状态，不能算失败：非零退出后用 `tasklist` 复核（不按错误文本匹配，
  文本随系统语言变化），确认不存在即返回成功；“查不清”（`process_exists` 出错）仍报原错误。
  同时给 Windows 分支补无效 PID 守卫（`0` 与 `> i32::MAX`），避免幂等判定把无效参数洗成成功。
  新增回归用例 `terminate_tree_is_idempotent_when_target_already_gone`（两平台都跑）。

- **LSP 四查询客户端（T323—T326，P5.3a，FR-782，ADR-078，2026-11-15）**：新增第 16 个成员
  crate `whcode-lsp`，把语言服务器的 definition／references／hover／诊断四个检索面接进库层。
  传输按 LSP 基础协议（`Content-Length` 必填、UTF-8、单条 1 MiB，超限显式报错不截断），
  服务器经 `.zcode/lsp.json` 显式 opt-in（≤4 台、参数 ≤16、扩展名 ≤16，坏配置显式失败），
  查询前必发 `textDocument/didOpen`；诊断先拉取（`textDocument/diagnostic`），回退推送缓存，
  **两者皆无时返回 `not_supported` 而不是空列表**。结果有界并置 `truncated`（位置 ≤100、
  hover ≤2000 字符、诊断 ≤100 条且单条 ≤500 字符）；客户端按查询期存在（reader 线程＋有界
  响应/通知通道＋Drop 时 shutdown→kill→join），不内置任何服务器、不复用客户端。
  **不含模型工具面**（`lsp_*` 四工具与 opt-in 注册属 P5.3b），也不声称已与 rust-analyzer 等
  真实服务器兼容验证——本批以 `std::io::pipe` 协议级替身取证。
  测试：`cargo test -p whcode-lsp` 19 项；layering／layout 与标准基线门禁通过。

- **沙箱强度评估与如实上报（T320—T322，P5.2 第一步，FR-781，ADR-077，2026-11-15）**：
  `doctor` 新增 `sandbox` 块（文本与 `--json` 同源），按**实际生效的面**给三档强度——模型无
  命令执行面为 `none`，仅有工具级控制（cwd 锚点／最小环境／凭据剥离／输出截断／超时杀树／
  并发闸门）为 `partial`，OS 层强制隔离生效且缺口清零为 `full`。OS 事实只在
  `whcode-platform::sandbox` 给出（`Active` 附机制名、`Unavailable` 附可操作原因）；未生效时
  缺口表**恒非空**（工作区外写入、凭据文件可读、网络不设限、磁盘无配额、二级命令走 PATH），
  逐条指向 ADR-070 威胁编号。执行面经 `shell_tool::build_governance` 判定（与真实注册条件
  同源），配置非法给 `sandbox_error` 而不静默降级。
  **当前两平台均为 `Unavailable`，故 `full` 不可达**：Windows 的 AppContainer／受限令牌需要
  `CreateAppContainerProfile`、`UpdateProcThreadAttribute(SECURITY_CAPABILITIES)`、
  `CreateProcess(EXTENDED_STARTUPINFO_PRESENT)` 与工作区 DACL 授权，本仓 `forbid(unsafe_code)`
  且依赖树无 Win32 绑定、`std::process::Command` 不暴露 `lpAttributeList`；强制隔离须另立 ADR。
  ADR-070 的 P5.2 复审结论＝未收敛（T3／T4／T5／T6 残余仍在，现由 `gaps` 运行时枚举）。
  测试：domain 5 项、platform 2 项、bin 4 项。

- **会话内容关键词检索（T316—T318，P3.3，FR-780，ADR-076，2026-11-15）**：侧栏原先只按
  标题/ID 找回会话（FR-746），现在可按**消息正文**检索——大小写不敏感子串（DuckDB
  `contains`，`%`/`_` 按字面量），搜索词 1—128 字符、返回 1—100 条（默认 20），每条只返回
  80 字符定长片段（换行/控制字符折叠为空格），无命中返回空列表、空/超长/缺参数为显式
  错误。入口：CUI `whcode session search --query <词> [--limit N]`、Web
  `GET /api/search?q=&limit=`；`session.read` 权限、SQL 只在 store、13 语言文案与契约命令树
  同步。**不做 FTS**（DuckDB `fts` 不在随包 DLL 内，需联网安装，与本地优先冲突），分词与
  相关性排序显式延后；GUI 入口登记 `Reserved`（T319），TUI 登记不适用——不声称四端对等。
  测试：store 6 项、app 4 项、CUI 1 项、Web 78 项与 5 项对等合同测试全绿。

- **PR 基准回归门禁（T311—T314，P7.2，ADR-075，2026-11-15）**：把“turn 首 token／
  会话切换／历史页”三个指标放进 PR 门禁——托管 runner 的绝对性能与 ADR-025 冻结值不可比
  （2026-10-25 已有环境噪声当回归的先例），故 PR 只判**同一 runner 类别内的相对回归**：
  三轮中位，`current <= baseline × 1.30` 或 `current <= baseline + 10 ms`（取宽者，绝对
  slack 兜住小基线的抖动）。新增 `p72_turn_first_token_latency` 夹具（走
  `run_turn_with_progress` 的首个回调，桩 Provider，测 harness 就绪延迟，不含网络与模型
  思考）与 `.github/scripts/benchmarks/pr-bench-gate.py`（`--write-baseline`／`--json`／
  `--self-test` 五条纯函数探针）；三个夹具支持 `WHCODE_PERF_ABSOLUTE_BUDGET=0` 测量模式
  （`perf-budget` 不设该变量，绝对预算照旧断言）。CI：windows lane 在 `pull_request` 跑
  门禁并上传报告，`perf-budget` 产出基线 artifact。**基线未取得或 runner 类别不匹配时输出
  SKIP 并明确不声称通过**。托管 runner 基线已取得并提交（run `43646760888`，
  `runner_class = Windows-2025Server-10.0.26100-SP0`）：turn 39.4 ms／switch 10.0 ms／
  history 39.1 ms（p50）；本机参考值为 23.6／7.3／24.3 ms（debug）。判据量实测后由 p95
  改 p50：同机双跑历史页 p95 抖 +54%、p50 只 +8%（尾部是页缓存/磁盘噪声），并且“基线缺
  指标”由静默跳过改为失败。同轮 perf-budget 的绝对预算步为红（NFR-209 p95 超 30 ms
  冻结值，环境差异，非回归）——基线步以 `if: always()` 独立产出。PR 级首判待首个 PR（显式缺口）。

- **ARM64 交付目标切 gnullvm（T308—T310，ADR-074，2026-11-15）**：ARM64 交付链由
  `aarch64-pc-windows-msvc` 改为 `aarch64-pc-windows-gnullvm`，三条 Windows lane 的工具链
  至此全部落在 LLVM 系列。与 amd64 的差别是**交叉**：rustup 没有 aarch64 的 gnullvm 宿主
  工具链，故 `windows-11-arm` runner 主机保持 aarch64-msvc，目标是 gnullvm，C 编译器用
  llvm-mingw 的 `aarch64-w64-mingw32-clang`（x64 程序、以 x64 模拟运行；产物是原生 ARM64，
  测试与安装验证仍在原生 runner 上真跑）。`setup-windows-llvm.py` 增
  `--rustup-toolchain`／`--rustup-target` 并去掉 `--no-self-update`（半装工具链会陷入反复
  同步）；`package-windows.py` 的 `--verify` 改为按架构放行。本机交叉尖峰：构建 EXIT=0、
  `IMAGE_FILE_MACHINE_ARM64`、无 vcruntime 导入。详见 `docs/adr/ADR-074-arm64-gnullvm-cross.md`。
  **CI 已回填（2026-11-15）**：platform-verification run `43627823914` 的 platform-windows-arm64
  success（测试／SSH 回环／feature 门控均为交叉构建＋原生运行）；build-release run
  `43630790885` 三 lane 全 success，arm64 包 `whcode-0.1.0-windows-arm64.zip`（31 119 633 字节，
  sha256 `a68373135e297a0500931dbe8bd3235927092a5ed23fd63a7b04e9ac9d581a72`），安装验证记录
  `target_triple = aarch64-pc-windows-gnullvm`、`machine = ARM64`；首轮 run `43627842215` 的
  冒烟路径红（仍指 `target/release/`）已由 `1b588de` 修掉。
- **gnullvm 首个发布包（2026-11-15，run `43623479584`）**：手动触发 build-release，三条 lane
  全 success——amd64 包的安装验证记录 `target_triple = x86_64-pc-windows-gnullvm`、包
  `whcode-0.1.0-windows-amd64.zip`（33 078 843 字节，sha256 `c4e73a77…6811`）；arm64 包该轮
  仍为 msvc 通道（`ff22ac49…2862`），gnullvm 交叉通道见 ADR-074 批次的回填。
- **依赖安全修复（2026-11-15）**：`russh` 0.65.0 → 0.65.1，修两条 low GHSA
  （GHSA-736f-c93q-9fwx：`try_sign` 在 await 后未复验 agent 锁；GHSA-9264-jvgf-6w2f：
  `kex_done` 的共享密钥回调早于服务端 host-key 验证）。用户批准升级；构建、clippy 与
  whcode-ssh 47 项测试全绿。

- **Windows 验收目标迁移到 gnullvm（T301—T306，ADR-073，2026-11-14 用户指令）**：
  验收目标三元组由 `x86_64-pc-windows-msvc` 改为 `x86_64-pc-windows-gnullvm`——Windows
  全链路的 rustc 目标、C 依赖编译器与链接器都换到 LLVM 系列（rustc gnullvm ＋ llvm-mingw
  20261104 的 clang／lld），不使用任何 GNU 工具链（gnullvm 只是 ABI 前缀）。新增
  `.github/scripts/setup-windows-llvm.py`（固定版本＋SHA256 校验＋`GITHUB_PATH`／
  `GITHUB_ENV` 接线，本地 `--print-env`）；`.cargo/config.toml` 显式声明 gnullvm linker；
  `fetch-duckdb.py` 增 `PAYLOAD_TRIPLE` 把 gnullvm 映射到 DuckDB 官方 MSVC 载荷（C ABI，
  实测链接与运行），`package-windows.py` 的宿主三元组改由 `rustc -vV` 实测；CI 五个 Windows
  作业与发布工作流 amd64 lane 全部切换（ARM64 交付链与回退 msvc 通道保持不变）。
  实测：全工作区构建 EXIT=0、测试 1205 通过／0 失败、clippy 零告警、release 两次链接
  SHA256 一致、`doctor --json` 报 `duckdb_engine_version: v2.0.0`；产物无 vcruntime 依赖。
  证据 `artifacts/gnullvm-migration-2026-11-14.md`；CI 首次实跑已回填（2026-11-15，run `43615687323`，提交 `c9b2755`）：platform-windows success（62 步零失败）、measurements success；首跑 run `43614186664` 的 ARM64 交叉检查红已修（该步摘除 llvm-mingw，cc-rs 不再拿它的 clang 编 msvc 目标）。build-release 的 gnullvm 包待 tag／手动触发（显式缺口）。

- **开工前标准文献研读规则（T300，宪法原则 X 知识面，2026-11-14 用户指令）**：
  `software-engineering-process.md` 新增 §1.6——任何工作单元开工前必须启发式研读相关
  标准化文献（ISO／IEEE／国标／官方文档／规范／建议）并吃透、落地，不得凭经验自造判定：
  以 `standards-baseline.md` 为唯一起点、按任务域映射候选（research/standards-alignment
  九域笔记）、一手文本优先、付费墙内标 `[待验证]`；吃透判据＝研读记录落盘（条款号＋
  本任务关系，由认知卡“现有证据”字段承载）；落地判据＝产物映射（FR／设计／契约／测试／
  ADR）；纯机械变更可裁剪。本条是知难行易在知识面上的直接体现——`knowing-before-doing.md`
  增命题 6 与卡字段承载；G0 退出判据第 8 项、G1/G2 活动、§8 自检、§9 缺口行接线；
  AGENTS.md（§1.2 第 7 条／§5 G0 行／§9 第 12 项／§10 条目）与 `philosophy.md` §11、
  engineering-doctrine（00 §11、01 G0 与 §7）镜像同步。证据：本地门禁链绿
  （check-knowing-first／check-docs-style／check-eol／check_counts／traceability）；
  CI 待运行（ADR-037）。
- **标准基线与对标结论落地（T296—T299，FR-779，ADR-072，2026-11-14）**：10 域约 45 份
  ISO／IEEE／GB／编程规范全景研读（用户批准范围“全景含安全关键＋文档＋门禁”），版本
  事实全部核验到年并按〔官／检／识〕三级标注，研究证据留 `research/standards-alignment/`
  （README＋五类判定矩阵＋九份域笔记）。落地三件：①`docs/guides/standards-baseline.md`
  标准基线单一事实源（现行版本／停用状态／五类判定／复审触发，含已停用与负向事实登记
  ——IEEE 1016/730/828 停用、12207:2026 取代 2017、“MISRA Rust”不存在等 8 项纠偏）；
  ②`.github/scripts/check-standards-baseline.py` 结构门禁接入 platform-verification.yml
  （默认模式管基线结构；`--strict` 管停用对象裸引用同行注记，含证伪探针验证，接入 CI
  时点登记于 ADR-072 复审触发）；③过程文档版本事实修订（规范依据补 12207:2026／
  42010:2022、IEEE 1016 停用注记；25010 改 9 特性并新增 §5.1 逐特性映射表）。思想采纳
  与明确不做清单（33000 评级、ISMS/AIMS 认证、SLSA provenance 带触发条件等）见 ADR-072。
  证据：门禁双模式绿＋负向探针转红；注：spec／tasks／checklist／process 的本批 hunk 随
  SDK 批次（FR-778）同窗落账，本批提交只含纯本批文件（并行协议，防账本先行于代码）。
- **出进程 SDK（T293—T295，FR-778，ADR-071，2026-11-14）**：`whcode sdk` 以行分帧
  JSON-RPC 2.0（stdio，单连接）暴露最小协议——`initialize`（协议版本协商：主版本兼容、
  minor 只增、破坏性升主版本，D14 不可逆承诺）／`session.create`／`session.open`／
  `turn.run`（阻塞至终态，活跃槽上限 1，槽满 busy）／`turn.cancel`／`events.follow`
  （seq 游标＋generation 世代提示——派生口径变化时客户端重算派生视图）；错误复用 CUI
  JSON 信封；事件出站走既有脱敏管线。并发档案（ADR-015 全字段）：单写者 stdout、
  有界出站通道（慢消费者 closed 帧关连重放）、活跃槽 RAII、Loom 豁免理由与回退方案
  （单工模式协议不变）在案；执行骨干全复用（turn 编排／取消／游标查询），`SdkGateway`
  注入（不新增 crate 依赖）。surface 新增 `sdk.serve`（CUI 已实现，其余三端不适用——
  机器面，feature-parity 同步）。审批口径与 CUI `llm run` 同装配（无人值守决策面属
  P6.3）。证据：bin 集成测试 10 项（帧矩阵／协商矩阵／槽互斥／世代推进／游标重放/
  取消竞态／背压关连）＋全工作区链全绿；CI 待运行（ADR-037）。
- **shell 工具与执行威胁模型（T290—T292，FR-777，ADR-070，2026-11-14）**：模型首次
  获得命令执行能力（proposal-v3 P5.1，D12 先威胁模型后代码）。**威胁模型先行**：
  ADR-070 登记 T1—T10（模型诱导执行／审批疲劳／凭据外泄／PATH 劫持／资源耗尽／工作区
  逃逸／拼接注入／闪窗残留／审计失真／payload 冒充）与全部残余风险（无 OS 沙箱，收敛
  点指向 P5.2）。**治理三层**：①审批——`SideEffectScope::ProcessSpawn`＋per-tool 默认
  `ask`（人见完整命令）；“持久允许”仅对白名单命中的**单命令**生效，复合脚本永不免审批
  （bash 图灵完备使任意脚本白名单不可判定——白名单只约束免审批通道，不承诺阻止执行）；
  ②资源界——超时缺省 30 s／上限 600 s（杀树）＋并发闸门＋输出尾部截断（worker 新增
  R-05 截断标志）＋脚本 64 KiB 上限；③留痕——ToolCall 事件＋FR-706 检查点四要素
  （脚本哈希／运行时指纹／`workdir_policy="workspace"`）。**默认关闭**（FR-704）：注册
  三条件缺一不注册——`.zcode/shell.json` 显式 opt-in＋bash 探测＋审批闸门在场（非交互
  装配模型面不可见）；配置写错显式失败。执行骨干＝执行器注入（`ShellExecutor` trait，
  tools 零新依赖）＋gitbash `execute_in`（temp 策略不动）；脚本经 argv 直传不经二次
  拼接；`WHCODE_*` 环境命名空间隔离。证据：tools 42／runtime 46／app 42／bin 白名单与
  装配测试全绿；CI 待运行（ADR-037）。
- **工具链升级 Rust 1.100.0 并采用新功能（ADR-069，2026-11-14）**：`rust-toolchain.toml`
  锁定值 1.99.1 → 1.100.0（上游 2026-11-12 发布；本机实测 rustc `0ef1bc386 2026-11-09`、
  cargo 1.100.0、LLVM 23.1.5），workspace `rust-version` 同步 1.100；AGENTS/宪法/README
  十三语种/CONTRIBUTING/决策与平台矩阵/依赖清单/spec 复核记录同步。采用 1.100 新功能：
  `CommandExt::show_window`——新增 `whcode-platform::process::configure_child_window`
  （SW_HIDE + CREATE_NO_WINDOW 双保险，含管道输出回归测试），落点 platform 无头命令
  （cmd/taskkill/tasklist/powershell）、resources 查询、runtime worker 与 MCP 服务器
  spawn，GUI 宿主子进程窗口按 SW_HIDE 与 CREATE_NO_WINDOW 抑制（视觉验收待 GUI 冒烟
  人工确认）；`str::trim_prefix`（SSE `data:` 解析）；never type `!`（store 非测试闸门
  占位）；Cargo `[lints.cargo] unused_dependencies = "warn"`（首轮零告警）。评估后不采用
  并登记理由：Allocator API（暂缓，需独立 ADR + 测量）、`main_thread_handle`（taskkill /T
  已有零残留门禁）、`DropGuard`／`bool::toggle` 等等价改写、依赖冷却（publish = false）。
  CI FreeBSD/NetBSD rustup 默认工具链同步 1.100.0；本机验证链全绿（fmt／clippy
  -D warnings／全量测试／资源铁律 session_switch RSS 98.1 MB 达标），CI 结论待运行回填
  （ADR-037）。覆盖率试点：whcode-app 89.94%（非阻断缺口，本批次未触碰 app 层，待补测）、
  whcode-store 90.02% 达标。**CI 首轮红的三处修复（ADR-069 修订，2026-11-14）**：run `43493963908` 归因——
  docs 门禁直引号（已随后续批次修复）；windows-arm64 测试 `STATUS_DLL_NOT_FOUND`
  （工作流相对 `DUCKDB_LIB_DIR` 绕过绝对化，四处改 `${{ github.workspace }}` 绝对路径）；
  `measurements` 同错（`build.rs::profile_dirs` 按 cargo ≤1.99 布局推导，1.100 重组
  `build/<pkg>/<hash>/out` 后静默跳过 DLL 复制——双布局兼容＋复制目的地增 `OUT_DIR`＋
  复制失败显式 panic，`let _ = copy` 的“错误的空”清零）。
- **回滚双路径（T288／T289，FR-775／FR-776，2026-11-13）**：新增两条互补的回滚通道，
  都不删除事实。**对话剪枝**：`session rewind --session --to-seq`（Web `GET/POST /api/rewind`）
  落 `SessionRewound` 边界事件，目标必须是 `0` 或 `TurnFinished` 的 `seq`（半截 turn 拒绝），
  模型上下文与对话尾按 `s <= target || s > rewind_seq` 派生——事件与消息全部保留、可审计、
  可重放；被剪消息不消耗上下文预算，回退后新增的消息重新可见。**文件前像**：每次成功的
  `write_file`／`edit_file` 在执行前抓取改前内容（`file_preimages`，schema v11），成功才登记；
  每会话 ≤50 条、内容合计 ≤8 MiB、单文件 ≤256 KiB，超限裁剪最旧；超限／非 UTF-8／新建文件
  显式登记跳过原因（不静默）。恢复 `session restore --session --exec-id` 默认 dry-run，
  `--yes` 执行前写 `preimage_restore` 审计（审计失败即不执行），只恢复工作区内路径；
  Web 提供只读 `GET /api/preimages`。能力面新增 `session.rewind`／`session.restore`／
  `view.preimages`，导出纳入前像表，`data-model.md` 补表。同时修正：前像抓取与登记失败
  都落 Failed 终态，不再留下“运行中”孤儿。证据：store 裁剪、app 剪枝与恢复、上下文与对话尾
  过滤、turn 端到端、Web 路由、CUI 命令测试；全量结果见 Check 383／384 取证；CI 待运行
  （ADR-037）。

- **计划模式（T287，FR-774，2026-11-13）**：会话新增计划模式状态——`PlanModeChanged` 事件
  （log-only、Critical，最新一条即当前值，分叉与恢复自动继承）。模型经 `plan_mode` 工具进入，
  turn 开头注入计划引导段；**软引导、不阻止任何工具**（引导段与工具投影都明写不强制，限制由
  审批与沙箱独立执行）。**退出必须经人复核**：审批伪工具名 `plan_mode_exit`（交互装配内置
  `ask`，无应答面时 fail-closed 并指明用户通道）。用户经 CUI `session plan --off` 与 Web
  `GET/POST /api/plan` 直接切换（不经审批、来源记 `user`），能力面新增 `session.plan`。
  同时修正一处既有缺陷：每轮派生的 system 消息（技能描述／MCP 告示／计划引导）此前会被
  落进 `messages` 并被 `append_turn` 的角色校验拒绝，现按 FR-722 口径不落表（下轮重新派生）。
  证据：tools 3 项、app 读取面 3 项＋turn 端到端 3 项、Web 路由 1 项、surface 20 项、
  工具目录 9 件逐字节一致、十三套语言目录同步；全量结果见 Check 382 取证；CI 待运行（ADR-037）。

- **模型目录（T286，FR-773，2026-11-13）**：剖面新增声明式 `models[]`（标识＋展示文案，
  ≤32 条，标识唯一且不含空白），装配期校验；目录非空时剖面默认模型与 `--model` 覆盖都必须
  是目录成员，目录外选择在任何请求发出前以 `invalid_state` 拒绝并列出可用标识（此前拼错的
  模型名只会以供应商 400 浮现）。目录为空表示未声明，选择保持自由——既有剖面文件不受影响。
  新增读取面 `whcode_app::llm::model_catalogue`（只读、无网络、不含凭据与端点）与 Web
  `GET /api/llm/models`，对话页剖面／模型改为选择器并显示实际发送的模型标识 badge
  （目录不可用时回退自由输入，不伪造空目录）；能力面登记 `llm.models`（CUI 按命令面排除、
  TUI／GUI 未排期、Web 已实现），十三套语言目录同步。证据：llm 3 项目录校验测试、app 2 项
  读取面＋turn 请求前拒绝 1 项、Web 未接线 1 项、surface 20 项、i18n 16 项、前端预算
  chat JS 5508 B／DOM 36 全绿；结果见 Check 381 取证；CI 待运行（ADR-037）。

- **交付物登记（T285，FR-772，2026-11-12）**：新增第八件内建工具 `present_deliverables`——
  模型可把工作区内**已存在**的常规文件登记为本会话交付物（每次 ≤4 个，去重；绝对路径、
  `..`、目录与不存在的文件一律拒绝）。登记落新事件 `DeliverablePresented`（log-only、
  Critical），只在调用成功后落、失败不落，载荷含规范化路径、计数与 `tool_call_id`。
  读取面 `whcode-app::deliverables::list` 按首次登记顺序去重、有界（≤200 事件／≤200 条）
  并显式标记截断；Web 新增 `GET /api/deliverables` 与对话页交付物卡（无登记隐藏、请求失败
  不伪装空清单），能力面登记 `view.deliverables`（CUI 按命令面排除、TUI／GUI 未排期、
  Web 已实现）。工具目录重生成（8 件）、事件契约枚举补正。证据：tools 3 项交付物测试、
  app 读取面 2 项＋turn 端到端 1 项、frontend_parity 10/10、前端预算 chat JS 4869 B／
  DOM 31 全绿；全量结果见 Check 380 取证；CI 待运行（ADR-037）。

- **会话待办工具（T284，FR-771，2026-11-12）**：新增第七件内建工具 `todo_write`——模型
  可整表替换本会话待办（`pending`／`in_progress`／`completed` 三态，条目无 id 与优先级；
  省略列表即清空），条目 ≤50、单条 ≤200 字符，超限拒绝不截断。清单以新事件
  `TodoUpdated` 持久化（log-only、Critical 分级——它是清单的唯一持久副本），turn 在工具
  **成功**后以同一纯函数 `snapshot_from_arguments` 规范化落快照，失败／被拒不落（不伪造
  空清单）。与 SDD 任务账本硬隔离：不写 `tasks`、不进入门禁与验收、不参与概览聚合，工具
  说明与工具目录都写明。配套：`ParamType::StringArray`（JSON Schema 子集加 `array<string>`）、
  `SideEffectScope::SessionState`（权限按写类判定、审批默认沿用读侧，规则表仍可覆盖）、
  读取面 `whcode-app::todo::current`（最近快照；无快照＝正确的空、缺失会话 `not_found`、
  损坏载荷 `parse_error`）、工具目录重生成（7 件）与事件契约枚举补正。证据：tools 70／
  app todo 2＋turn 端到端 1 等测试全绿，全量结果见 Check 379 取证；CI 待运行（ADR-037）。

- **事件三态分类视图（T283，FR-770，2026-11-12）**：`whcode events list/export` 与 Web
  `/api/events` 的输出逐条标注事件在模型上下文中的状态：`current`（在上下文窗口内）、
  `shadowed`（有对话消息孪生但不在窗口内——被压缩摘要代表或预算截断，原文仍可查）、
  `log_only`（无孪生，纯审计/观测事件）。判定复用模型自己的历史派生函数
  `context::load_context`（同一 fold surface），孪生由 `store::query::message_seqs_in_range`
  按 `MSG-<seq>` 判定；纯派生——不新增列、不写库（测试断言事件/消息/context_windows 行数
  不变），折叠后视图自动跟随。`EventsExport` 增 `states`（与事件同序）与 `state_counts`，
  CUI JSON/JSONL 头与人类行 `[state]` 标注同批。同时登记既有事实：`context_windows` 的窗口
  边界是压缩发生时本 turn 的事件区间，不是被折叠原文的消息区间，故三态不据其推断（ADR-066
  决策 7，`data-model.md` 已注记）。证据：store 1 项＋app 2 项＋bin 1 项新测试全绿，
  全量 `cargo test --locked --workspace` 见取证记录；CI 待运行（ADR-037）。

- **会话分叉（T282，FR-769，2026-11-12）**：新增 `whcode-store::fork_session` 与 CUI
  `whcode session fork --session --at-seq [--title]`：在源会话 turn 结束边界（`TurnFinished`
  事件；0＝空分叉）创建新会话，复制事件前缀与边界轮尾随消息（`append_turn` 事件先于消息
  落表，故“下一事件之前”的消息恰好收进边界轮、不混入下一轮用户消息），源会话不变；
  序号基线取 events/messages 双表最大（保持“序号即物理先后”不变量）；事件与消息各
  ≤ 2000、超限拒绝不截断；单事务提交、失败整体回滚。schema v10：`sessions` 增
  `parent_id`／`forked_at_seq`／`inherited_event_count`，`events` 增 `origin_event_id`
  与唯一索引 `idx_events_origin`（入必需索引注册表，打开校验）；导出/导入按
  `duckdb_columns()` 动态覆盖新列并有往返回归测试。app 层按 `SessionCreate` 判定权限、
  缺省标题“{源标题} (fork)”；`session.fork` 入能力面登记与对等矩阵（CUI 已实现、TUI/Web
  预留、GUI 按只读 v1 排除）；四键文案随十三套目录同批并同步 PO；决策与已知限制见
  ADR-065。证据：全量 `cargo test --locked --workspace` 1124 通过／0 失败，store 137
  （fork 4＋往返 1）、app、bin 端到端、`frontend_parity` 10/10；Check 377 取证详见
  checklist 第二十六层；CI 待运行（ADR-037）。

- **界面文案代理审校第三批（2026-11-11）**：复核第二批之后新增的 71 键（B3 工具卡与审批、
  B4 面板与规则、B5 分享、CUI／TUI 工具文本）在 ja／ko／ru／fr／es／de／ar／ur／zh-TW 的
  表现，修订 28 处：bn“সাবএজেন্ট চালা”（চালা＝棚屋）改为“রান”；ur 子代理运行与迭代
  用词、hi／ur 工具术语统一；es“pasos”改为 llamadas；fr 双重 et 与 mcp.json 句式；ar
  撤销规则、空态与毫秒拼写；zh 分享路径“不得已存在”改为“不得预先存在”。键集合与占位符
  不变，PO 同批重生成；ADR-062 修订记录已追加，“待母语审校”限制不变。

- **CUI／TUI 工具调用结构化文本（T256／T257 补遗，FR-743，2026-11-11）**：新增
  `whcode-app::tool_call::describe`——把 `ToolCallStarted`／`ToolCallFinished` 载荷投影为
  工具名、调用 ID、执行 ID、状态、耗时、输出摘要（字段有界：名与 ID 64、输出 200、错误 64；
  参数不入事件 payload 的口径不变；损坏载荷或非工具事件返回 `None`，不伪造）。TUI 事件
  视图与 CUI `events list/export` 的人类可读输出经 `whcode-bin::tool_call_text` 同源渲染；
  结束事件按同页开始事件 `tool_call_id` 配对工具名，未配对显式显示 `?`。四键文案随十三套
  目录同批（`tool.call.started`／`finished`／`output`／`error`）并同步 PO。证据：app 4/4、
  bin 4/4、CUI 1/1、domain i18n 16/16；Check 348 转 exercised。

- **B5 结题对账（T263，FR-739—753，2026-11-11）**：`plan-ui-zcode-alignment.md` §9 按
  domain-M2 六个勘察面＋视觉 token 逐项登记实现／部分实现／有意差异／预留，未实现项
  全部指向 Check 缺口或对账行，无静默差距；双端预算复测 Web 全绿（JS gzip 10704／7811／
  4595 B、CSS 3009 B、DOM 90／134／27），GUI 本机空闲采样工作集 95.7 MB、私有 59.4 MB、
  句柄 252、CPU 0.0%，线程 28 归 ADR-042 已登记残余（CI 探针 17）；ADR-056 后续三项
  确认两项移交（GUI 事件游标推进、TUI 对话输入整合）。Check 348 的 CUI／TUI 结构化
  工具文本仍为 missing，下一步同批收口。

- **B5 会话分享脱敏导出（T261，FR-752，2026-11-11）**：新增 `whcode-app::share` 与
  `whcode session share --session --out`。导出会话元数据＋任务清单＋事件流为本地 JSON；
  事件载荷固定经 `trace::sanitize` 的 `redacted` 级（不提供 full 选项），包内注明
  `trace_level`／`redacted`；`sha256` 覆盖规范 JSON 主体（键排序＋紧凑编码）供完整性核对；
  原子写盘且不覆盖既有文件；事件 ≤ 2000（超限显式 `truncated`）、主体 ≤ 16 MiB（超限拒绝）。
  威胁模型（资产／威胁／措施／残余风险／复审触发）入 ADR-057；能力面 `session.share` 入
  对等矩阵，其余端按 `cli_local_admin` 排除。文案 3 键随十三套同批。证据：app share 4/4、
  bin 派发 1/1、契约 `session_share_source_uses_no_network_api`。

- **B5 diff 呈现对齐（T260，FR-605／624，2026-11-11）**：GUI diff 视图改专用渲染——unified
  文本行＋3 px 内嵌色条，`+`／`-`／上下文三态着色且标记字符始终保留；zcode 系取
  `theme_tokens` 冻结终端调色板（`#1e8a3e`／`#e03131` 与 `#46bf72`／`#ff5c5c`），既有四套
  回落前景色，不引入主题外颜色；RTL 色条随行序镜像。Web 对话页 diff 行按标记分类
  `.diff-line add|del|ctx`，CSS 用逻辑属性与 `var(--diff-*, var(--fg))` 回退，zcode 块内
  `--diff-added`／`--diff-removed` 受契约测试约束与调色板同源。数据面与 200 行上限不变；
  与 ZCode 1200/180k/800 护栏的差异在 `docs/guides/ui-design.md` §14 登记为有意。
  证据：GUI 34/0、Web 73/0；前端预算 app JS gzip 10704 B／CSS 3009 B／DOM 134。

- **B4 高级面板与审批规则设置（T258／T259，FR-749—751，2026-11-11）**：新增 `whcode-app::panels`
  只读数据门面（技能库扫描＋可达性、MCP 配置态＋最近事件窗口观测、子代理开始/结束事件配对、
  审批规则视图；各行有上限常量，缺失配置显式为“正确的空”）。GUI 以 `s` 打开高级面板（取数只在
  准备阶段；turn 运行中冻结取数、仅允许关闭），四区＝子代理运行／技能库／MCP／审批规则，
  规则行可撤销（经 `FrontendCommand::ApprovalRuleRevoke` 命令门面）。Web 设置页新增四区与端点
  `GET /api/approvals/rules`、`POST /api/approvals/rules`、`POST /api/approvals/rules/revoke`、
  `GET /api/subagents|skills|mcp`——认证与 Origin 前置、turn 期间随 `busy_or_static` 503；本地
  规则只存 `allow`／`deny`（`ask` 不可持久化），写入/撤销走能力检查＋`permission_change` 审计
  （审计失败阻断）。子代理事件新增 `exec_id`／`output_summary`／`duration_ms` 字段，GUI 与 Web
  状态码到词条映射同口径。文案 40 键随十三套目录同批（审批规则 10＋高级面板 30）；PO 同步。
  能力白名单扩至 13（`approval.rule.read`／`approval.rule.write`），能力面登记 6 行并入
  `feature-parity.md` 与 Web 路由映射。证据：`whcode-app --lib` 207/0、`whcode-gui --lib` 33/0、
  `whcode-web --lib` 72/0、`whcode-bin --bin whcode` 107/0（新增规则路由与面板路由测试各 1）、
  前端预算 settings JS gzip 7811 B／CSS 2638 B／DOM 134；Check 350／354／355／356 取证转勾。

- **临时构建物与缓存清理加强（2026-11-10）**：`clean.py` 的 `target` 范围扩到
  `git worktree list` 登记的每个工作树（原先只清仓库根，单棵验证工作树可达 15 GiB）；
  新增 `cache`（仓库内 `__pycache__`／`*.pyc`）与 `download`（`local/` 下载缓存与旧发布目录：
  `duckdb-cli-*`、`release-*`、`ci-*`、`audit*` 与压缩包）两个 scope；TEMP 残留同时回收文件
  （原先只清目录，遗留 `whcode-ssh-proto-trust-*.known_hosts` 因此长期堆积）。输出改为按
  scope 汇总并按体积排序（`--verbose` 列全部）；0 字节对象被系统 ACL 拒绝时登记阻塞，不再让
  退出码长期为 1。AGENTS.md 新增 §7.2：清理对象、触发阈值（`target/` 合计 > 60 GiB、
  TEMP 残留 > 200 个、任务收口与发布打包前）与证据口径；`repository-layout.md` 同步。
  证据：本机 `--apply --record` 从 119.79 GiB 候选中删除 118.30 GiB
  （`artifacts/clean-run-20261110-222518.json`，本机证据不入库）；阻塞 26 个 0 字节目录
  （ACL 拒绝，需管理员），`D:\WHCode-wt-rtl\target` 因 2026-11-08 启动的两个遗留 `whcode.exe`
  仍占 232 MiB。

- **B3b GUI 交互面：工具卡与四态审批（T256，FR-743／FR-745，2026-11-10）**：对话视图
  新增工具卡（`TurnSignal` 观察信号，字段与 `ToolCallStarted`／`ToolCallFinished` 同名；
  上限 20 张，输出截断 200 字符）与四态审批按钮（本回合／仅本次／记住规则／拒绝）。
  审批请求经有界通道（64）推给界面后同步等待决定；通道拥塞时立即按无应答者返回
  （`unavailable`，fail-closed），不占用等待预算。`run_turn_with_approval` 增加观察回调
  参数（`None` 行为不变），`ToolCallFinished` payload 新增 `duration_ms`（四端可显示
  时长）。GUI turn 装配改用交互口径：`with_approval` → `to_policy_interactive` →
  本地已存规则 → `ApprovalGate::for_store`，`shell` 默认询问；TUI 同步入口仍默认 allow。
  证据：`whcode-app --lib` 202/0（含新用例
  `observer_receives_tool_signals_and_finished_event_carries_duration`）、`whcode-gui --lib`
  31/0（含卡片有界与四态回传两条）、`whcode-bin --bin whcode` 106/0；新文案 12 键随十三套
  目录同批。
  未闭环：CUI／TUI 工具卡结构化文本（Check 348 的四端判据）、设置页规则撤销入口
  （T258／T259，Check 356）。

- **B3b Web 交互面：工具调用卡与四态审批（T257，FR-743／FR-745，2026-11-10）**：对话页
  新增工具卡（事件源 `ToolCallStarted`／`ToolCallFinished`，按 `session_id` 过滤跨会话
  帧；卡片上限 20、输出有界，参数不入事件正文）与四态审批按钮（本回合批准／仅本次／
  记住规则／拒绝）；turn 运行期间按 1 s 递归 `setTimeout` 轮询 `GET /api/approvals/pending`，
  提交走 `POST /api/approvals/decide`，结束后停止轮询并回落一次刷新。页面文本经
  `/api/i18n` 加载，13 个新键随十三套目录同批落地（缺失即回退中文静态文案）。样式只用
  逻辑属性，RTL 不新增物理方向。`serve --web` 改走交互口径（`serve_approval_policy`：
  内置 `shell = ask` → 配置 → 本地已存规则），破坏性工具默认询问；CUI／TUI 仍用默认
  allow，行为不变。证据：`whcode-web --lib` 70/70（含新契约测试
  `chat_page_ships_tool_cards_and_four_state_approval`）、前端预算（chat JS gzip 4487 B）、
  `whcode-bin` 新用例 `web_assembly_asks_for_shell_and_lets_stored_rules_win`。
  未闭环：GUI 工具卡与四态对话框（T256）、设置页规则撤销入口；Check 348／350 以双端
  为判据，保持未勾。

- **B3b 后端前置：四态审批语义与本地规则存储（T256／T257 部分，FR-745，ADR-064 修订，
  2026-11-10）**：四态按用户决定落为“批准（本回合内该工具不再问）／仅本次／拒绝（写
  deny 规则）／记住规则（写 allow 规则）”；`ApprovalAnswer` 增加三态（旧三态保留，
  CUI／TUI 不变），闸门增加回合放行集合与规则写入端口，记住类应答在执行线程、登记前
  落库，存储未接线或写失败一律阻断。schema v9 新增 `approval_rules`（只存 allow／deny，
  上限 256，`CHECK` 拒绝 ask）；生产 `StoreAuditSink`／`StoreRuleWriter` 闭合 F4 缺口；
  `AuditSink` 去掉 `Send + Sync` 约束（同步单线程，可持 DuckDB 连接）。新增
  `approval.rule.read|write` 能力与设置页门面，变更写 `permission_change` 审计；
  `with_builtin_destructive_ask` 提供“仅 shell 默认 ask”，Web 装配已启用。
  **Web 装配已接线**：`serve --web` 经 `serve_approval_policy` 构造策略；turn 工作线程经
  `run_turn_with_approval` + `authorize_with_conn` 用自身连接写审计与规则；
  `GET /api/approvals/pending`／`POST /api/approvals/decide` 不触库、turn 期间可达。
  未闭环：GUI 工具卡与四态对话框、设置页入口（T256 与 Check 348／350 保持未勾）。

- **界面文案代理审校第二批（hi／bn 术语对齐，2026-11-09）**：机械扫描发现 hi／bn
  目录大量界面词仍以英文概念词出现（`session`／`task`／`database`／`runtime`／
  `profile`／`executor`／`checkpoint`／`indexes`／`workspace`），与同目录既有译法
  （`सत्र`／`कार्य`／`সেশন`／`কাজ`）自相矛盾。本批按目录内既有术语逐条对齐：hi 113 行、
  bn 108 行；另修 de `gui.chat.cancel`（Stoppen→Abbrechen，与 `gui.op.cancel` 统一）、
  ar 两处 `لا نقاط` → `لا توجد نقاط`、ur `checkpoint` → `چیک پوائنٹ`。键集合与占位符
  不变，PO 源文件同批重生成；`dry-run`、命令名与协议缩写按各语言既有惯例保留。
  母语者逐条确认仍开放（ADR-062 已知限制不变）。

- **Web 元素级 RTL 镜像收口（T279 后续／FR-766／Check 374，ADR-062 修订，2026-11-09）**：
  Web 侧原先只到文档级 `dir="rtl"`，现确认元素级镜像由逻辑方向属性与 `dir` 共同承担：
  `styles.css` 不含物理 `left`／`right`、`text-align: left|right`（`assets.rs` 单测为
  不变量），两栏网格与 flex 行序随 `dir` 自动翻折。`web-ui-check.py` 增加真实浏览器几何
  断言——RTL 下侧栏在主区左侧、tab 首项在末项右侧，LTR 对照相反——并已在本机 Chromium
  跑通（阿语服务 `WHCODE_UI_LOCALE=ar`：侧栏 `x=16` 对主区 `x=292`，tab 首项
  `x=1010.4` 对末项 `x=652.6`）。证据 `artifacts/rtl-web-2026-11-09/`（三页截图与
  `summary.json`，verdict=GO）。BiDi 重排与阿拉伯文／印地文等字形回退仍按 ADR-062
  登记为限制。

- **WS 逐块中继 M7 用例 7—10 收口（T251／FR-742／ADR-058，2026-11-09）**：以桩 Provider
  剧本补齐离线证据，修掉两处真实缺陷——①delta 帧此前把裸 JSON 写入 WS 流（浏览器按
  RFC 6455 解析会帧错位），现于广播前统一 `ws::encode_text_frame`；②turn 期间 `GET /`、
  `/chat` 实际返回未注入业务数据的外壳 200，与 §2.3 清单不一致，按 §3.1 收口并把触库
  判据固定为 `/api/sessions`。用例 8 三指标实测：首帧 delta 1006 ms、触库路径 503
  `backpressure`＋`Retry-After: 1`、`/api/llm/cancel` 200、`/ws` 101、`event_missing` 0；
  资源实验 turn 期间线程 +1、结束后回基线、句柄不增长；归档
  `artifacts/turn-ws-relay-2026-11-09/`。用例 11 按缺口登记（回退树无工厂注入缝隙）。
  **CI run `42680588379`（commit `239eeb6`）全平台 success，T251／Check 347 已转勾**；
  前两次红是测试时序假设（第二个 turn 被并发槽位 503 拒绝后仍等持锁），已修，非产品缺陷。

- **工具级交互审批接线（T255／FR-744／Check 349，ADR-064，2026-11-09）**：审批闸门接入
  `execute_tool_call`（参数校验后、三步登记前），FR-744 从类型证据变为行为证据。规则解析
  per-tool 覆盖＞副作用范围默认（`[approval]` 配置段，加载期校验、非法值拒绝）；默认全
  `allow` 行为兼容，`ask`／`deny` 仅显式配置生效；`deny`／明确拒绝→`rejected`
  （`permission_denied` 不可重试），`ask` 无应答者→`unavailable`（fail-closed 不含糊）；
  `ask` 写 `approval_asked`／`approval_decided` 成对审计（只带 `exec_id`／工具名／规则，
  不带参数正文），`allow` 不写审批审计；审计写入失败阻断执行；待审批表有界 64 条
  （满即 backpressure），应答者同步调用不建线程，等待预算默认 120 s 硬上限 600 s；
  MCP 投影工具同位置接入；新增 `run_turn_with_approval`（既有 `run_turn`／
  `run_turn_with_progress` 签名与行为不变）；`ToolCallFinished` 事件新增 `error_code`。
  已知缺口（ADR-064 已登记）：装配根 `[approval]` 消费方未接线（配置当前只有解析与校验
  消费者，无生效路径），归装配批次；子代理内部调用不走二次审批；审批 UI 属 B3b
  （T256／T257）。验证：`whcode-app` 197／`whcode-domain` 69／`whcode-bin config` 12
  全绿，clippy app／domain／bin 三 crate 零告警（`serve.rs` 的并行在途改动另批复跑）。

- **预览机制评估结论（T262／FR-753／Check 358，2026-11-09）**：`docs/guides/preview-evaluation.md`
  登记结论——**产品侧不做** CDP＋Playwright 浏览器预览，理由是它不增加可判定证据（页面的
  验收答案已在直出契约测试、`web-ui-check.py` 与 `gui-probe` 中）、引入浏览器驱动与本地优先
  及零运行时依赖冲突、与 ADR-014 的前端和解不一致、上游研究自标开发态低优先级；同时写明
  不做的代价、已知限制与四条“命令＋判定”复查触发（含 2027-05-09 或下次 UI 批次结题的时限
  复查）。事实核验：`crates/**/Cargo.toml` 检索 `playwright|chromium|cdp|devtools` 零命中，
  产品依赖树无预览依赖；“测试侧 Playwright 仅作验收（Check 294）”与“产品侧预览能力”的界限
  成文，避免把 CI 的浏览器验收误读为已引入预览。`docs/guides/README.md` 索引同步。

- **TUI 行后端测试环境无关化（2026-11-09）**：`rowbackend::tests::style_is_emitted_once_per_run`
  断言 SGR 颜色序列，而 crossterm 按环境变量 `NO_COLOR`（非空即整段抑制颜色输出）决定是否
  写颜色序列，导致该断言在 `NO_COLOR=1` 的环境里必然伪失败（本机复核即命中，left 0 ≠ 1）。
  测试二进制内以 `Once` 固定启用 ANSI 颜色（`force_ansi_colors_enabled`），产品行为继续尊重
  `NO_COLOR`（用户的退出权与可撤销默认值）。修复后 `cargo test -p whcode-tui --lib` 在
  `NO_COLOR` 有/无两种环境下均 75/75 通过；属测试保真度修复，产品输出零变化。

- **README 十二语译文三审三校（代理审校批）**（2026-11-09）：对 README.en／zh-TW／ja／ko／
  ru／fr／es／de／ar／hi／ur／bn 逐份对照源文审校，约 55 处修正：ru 语义反向（“项目由
  社区维护”被译作“项目支持社区”）与门禁句主客颠倒；de 冠词性别错误（“Eine
  Coding-Harness”）与同款颠倒、复合词“Abnahmesziel”纠错；hi 语序颠倒（“项目由社区维护”
  句）与 `<session ID>` 未译占位符（上批目录审计漏网项）；bn／hi 正文残留拉丁串 `tool`
  分别改为 টুল／टूल；bn 用“শংসাপত্র”（证书）误指凭据，改 ক্রেডেনশিয়াল；ur／hi／bn 把
  “现场验收”误作“机会／场合”，统一改为“现场（on-site）”义；ko 表头“위치”应为“역할”、
  统计术语“분위값”应为“분위수”；ja／ko 的“行列／행렬”按技术文惯用语改
  “マトリクス／매트릭스”；ja 标题“参加”改惯用“貢献”；zh-TW 把 Harness 译作“編碼代理
  框架”，还原为源文保留的英文术语；十二语共同的“三方追溯”直译（“三个方向”类）逐语改
  地道说法。结构对齐机械核验（标题／链接／表格／加粗／代码块剔除注释与尖括号占位符后
  与源文全等）通过，`check-eol` 0 违规、`check-docs-style` 无违规。登记口径：代理审校
  （模型）完成；母语者确认仍是路线待决项，保持开放。

- **界面词未译泄漏修复（bn／hi 目录审计批）**（2026-11-08）：十三套内建目录机械审计
  （键集全等 411、占位符跨语言 0 错配、PO 漂移 0）发现 bn／hi 各 8 处界面词与同目录
  自身译法矛盾——`Checkpoints`／`Sessions`／`Tasks`／`Runtimes` 与
  `gui.checkpoints.hint` 中的按键名引用保留英文，而同目录 `menu.sessions`＝`সেশন`
  （bn）／`सत्र`（hi）、`menu.tasks`＝`কাজ`／`कार्य` 已译。按目录内既有术语补齐：
  bn `চেকপয়েন্ট`／`সেশন`／`কাজ`／`রানটাইম`，hi `चेकपॉइंट`／`सत्र`／`कार्य`／`रनटाइम`；
  PO 源文件经 `i18n-po.py` 同步（bn／hi 重写，ur 规范化）。审计保留项（非缺陷）：
  `web.tab.diff` 在 zh-CN／ja／ko／bn／hi 保留 `diff` 技术词（zh-TW／ru／fr／es／ar
  本地化属既有差异）；`cui.font.dry_run` 各目录按自身借词惯例处理（ja／ko／bn／hi
  正文通篇用 `dry-run`，标记随之，不改）。母语三审三校（路线待决项）仍开放。

- **RTL 布局镜像（FR-766／T279／Check 374，ADR-062）**（2026-11-08）：阿拉伯语与乌尔都语
  下三端视觉顺序按阅读方向镜像，方向判定统一走 `whcode_domain::i18n::is_rtl_locale`。
  ①CUI：`Styler::with_locale` 按会话语言开镜像——记录行的值在前、标签靠行尾右对齐，
  表格反转列序，`--json` 信封不受影响（`crates/whcode-bin/src/cui_dispatch.rs` 的
  `human_styler` 统一接线）；②TUI：`layout_columns` 反转逻辑列序并取反列内对齐，导航栏
  移到右缘，选中标记 `>` 镜像为 `<`，滚动位置标注改挂左缘；③GUI：`mirrored_order` 反转
  六处行容器子项顺序（会话操作按钮、聊天控制行、会话筛选行、任务行、操作面板、侧栏与
  主区），界面不使用方向性字形故不涉及箭头翻转。Web 仍只有文档级 `dir="rtl"`，元素级
  镜像按 FR-766 登记为缺口，不冒充完成（`docs/guides/ui-design.md` §7）。
  验证：`cargo test -p whcode-cui --lib format` 8 项、`cargo test -p whcode-tui --lib`
  75 项、`cargo test -p whcode-gui --lib` 29 项通过；LTR 语言布局由既有回归测试保证不变。

- **治理文档一致性批次（全量扫描，2026-11-08）**：对 `docs/`、`engineering-doctrine/`、
  `specs/`、`AGENTS.md`、README 共 154 份 md 做机械扫描（Markdown 相对链接 0 失效；
  反引号路径引用 21 处失效项逐条查证）。落盘修复：①`docs/guides/project-status.md`
  快照刷到 2026-11-08 实测（FR 146／任务 281（完成 270）／Check 376（missing 10）、
  证据态 exercised 317；能力面 58 条与四端分布重计）；②`docs/matrices/compatibility.md`
  检查点计数 358/346/12 → 376/366/10；③`docs/guides/module-design.md` 能力面 54 → 58 条；
  ④`docs/guides/long-line-plan.md` 计数注记同步；⑤`docs/guides/README.md` 索引补
  `tool-catalogue`／`evidence-states`／`review-protocol`／`milestone-review`／
  `long-line-plan`／`parallel-session-protocol` 六行；⑥`docs/guides/cui-manual.md`
  未接线清单剔除已由 `llm run` 取代的陈旧 `run` 项、补 `session switch`；⑦`AGENTS.md`
  头部日期 2026-11-03 → 2026-11-08；⑧账本与基线：T113（bsdshell 实际落
  `providers.rs::BsdShellProvider`）、T117（实际落 `ADR-020-allocator.md`）、T189（纯类型
  在 `whcode-domain/src/tls.rs`、握手在 `whcode-bin/src/tls.rs`）追加“落点修订”注记，
  `spec.md` FR-626／FR-627 证据路径纠正为实际文件（`whcode-web/src/tls.rs` 从未存在，
  依据 ADR-040 代码归属；`settings.html` 实际在 `frontend/` 直下）。历史名 `ci.yml`／
  `platform-windows.yml` 等保留原路径不篡改（ADR-037 全局解读与带日期复核记录口径）。
  验证：check-eol／docs-style／check_counts／traceability／knowing-first／i18n-po 全绿，
  `frontend_parity` 10/10（矩阵与 `SURFACES` 同源）。

- **工具目录成为受校验产物（FR-768／T281／Check 376，ADR-045 修订）**（2026-11-08）：
  `docs/guides/tool-catalogue.md` 由 `whcode-tools::catalogue::render_catalogue()` 从
  `provider_manifest()` 与工具元数据生成（名、说明、参数表、副作用、执行预算、输出契约），
  契约测试逐字节比对、漂移即红；重新生成：
  `WHCODE_UPDATE_TOOL_CATALOGUE=1 cargo test -p whcode-tools catalogue`。目录头部记
  `manifest-fingerprint`（FNV-1a 64），用于复核“文档与代码同源”。当前覆盖 6 个内置工具；
  MCP 运行期工具不计入（模块文档声明该局限）。

- **迁移前自动备份（FR-767／T280／Check 375，ADR-063）**（2026-11-08）：库文件已存在且 schema
  版本落后时，装配根在打开主连接**之前**自动复制一份库文件到 `<workspace>/backups/`。
  ①时点：只在新旧版本落差时备份一次，新库、同版本重开、版本更高（降级）都不复制；
  ②完整性：复制同时以 64 KiB 缓冲流式计算 SHA-256 并核对字节数，`verify_backup` 可复算，
  不符返 `invalid_state`；③有界：`MAX_BACKUPS=5`，文件名十三位零填充时间戳使字典序即时间序，
  裁剪按该序删最旧，目录扫描上限 256 条，遗留 `.partial` 每次备份前清理；④fail-closed：
  `CHECKPOINT`、复制或裁剪任一步失败即以 `?` 阻断迁移，不出现“无备份却已升版”；
  ⑤Windows 时序：DuckDB 独占库文件（连接期间复制得 `os error 32`），故实现为“短连接读版本
  →`CHECKPOINT`→释放句柄→复制”；⑥提示只打一行 `eprintln!`（路径、迁移前版本、字节数、
  SHA-256，不含库内容）。测试：store 6＋bin 1 端到端；`whcode-store` 新增 `sha2` 依赖
  （与 `whcode-app` 同版本 0.11.1，不新增第三份实现）。`docs/guides/disaster-recovery.md`
  的恢复流程同步为“导出回灌／迁移前副本”双路径。CI 待运行（ADR-037）。

- **工具输出契约与渲染投影（T269／FR-759，ADR-060 项 F）**（2026-11-08 补账）：工具可声明
  输出 schema 与模型面渲染，展示面与模型面分离。①`ToolDescriptor.output_schema`（可选 JSON
  Schema 子集：`type`／`required`／`properties`／`additionalProperties:false`）；
  ②`ToolOutput.value` 承载结构值，`Tool::render(args, value)` 为模型面投影（默认紧凑 JSON），
  `Tool::finalize` 固定“校验 → 投影 → 统一截断”顺序；③校验失败是结构化错误
  （`invalid_state`、`retryable=false`、`details.violations` 逐条列缺字段／类型不符／未声明
  字段），不当作成功、不静默裁字段；④展示面上限 `MAX_OUTPUT_VALUE_BYTES`（2 KiB），模型面
  仍受 `MAX_TOOL_OUTPUT_BYTES`（64 KiB），两侧各自带截断标记；`ToolCallFinished` 增
  `output_value` 键（纯文本工具为 null），既有六件套行为不变。测试：registry 4 项。CI 待运行。

- **上下文压缩升级为模型摘要（T265／FR-755，ADR-060 项 B）**（2026-11-08）：超预算时先做一次
  模型摘要再回退结构折叠。①新模块 `whcode-app/src/compaction.rs`：独立 `request_id`
  （`<turn>-cmp-<iteration>`）与 `purpose=compaction`、显式 `max_tokens=1024`、与 turn 共用
  取消令牌、单次失败即回退（不重试）；②有界：转写 48k 字符（头 1/3＋尾 2/3＋中段标记）、
  摘要 8192 字符（超限截断并标 `truncated`），超限只停止累积、不取消共享令牌；③三事件
  `CompactionStarted`／`CompactionSummary`／`CompactionFinished`：start 在摘要调用前单独提交
  （崩溃留孤儿锁），store 新增 `orphan_compactions` 按 `request_id` 配对检测，下一个 turn 以
  `ContextState(orphan_compactions=N)` 呈现；finished 记 `applied`／`failure_code`／
  `summary_skipped`；④摘要成功但装配后仍超预算 → 不采用并回退结构折叠，摘要正文仍可查；
  ⑤ADR-051 同步修订（v1 的“LLM 摘要显式排除”被取代）并补“已知限制与失效条件”节。测试：
  compaction 8＋turn 4＋store 1＋domain 1。CI 待运行（ADR-037）。

- **Phase 1 治理尾批收口（T271—T275／FR-761—764，ADR-060 项 H—K）**（2026-11-08）：
  ①`docs/guides/evidence-states.md`：七值证据态与外部五态映射、逐态判定问题与最低可复现
  证据、五条升级／降级判据，明确拒绝分数天花板并禁止任何界面展示 Check 分数；与
  `docs/guides/review-protocol.md`（评审条文：三证据域独立、硬上限 3、调和冻结、八道质量门、
  发现四要件）及既有 `milestone-review.md`（执行流程）分工并在文件头互相指向；
  ②`.github/scripts/check-adr-limits.py`：新 ADR 须含“已知限制／失效条件”承载节，
  存量（`ADR-001`—`ADR-062` 与 `ADR-DB-BUILD.md`）白名单豁免，缺失即失败；
  ③`.github/scripts/check-coverage.py`：`whcode-app`／`whcode-store` crate 级行覆盖阈值 90%
  （实测 90.35%／93.56%，豁免清单为空且每条须带理由），CI `coverage-pilot` 按 ADR-060 项 I
  只在 schedule／手动触发、非阻断；首轮 app 89.70% 未达标，补 `views` 形状与 `surface`
  稳定标识两项契约测试后过线；④`.github/scripts/smoke-sensenova.py`：真 API 冒烟三态
  `pass／skip／fail` 写 artifact，无凭据 `SKIP` 不计通过，实测有凭据路径 HTTP 200／1221 ms；
  ⑤T268 usage 锚点补账（代码 `311209d`，净树复跑 store 3／app 4／migration 1 全绿）。
  证据归档：`artifacts/coverage-phase1-2026-11-08.json`、
  `artifacts/sensenova-smoke-2026-11-08.json`。CI 待运行（ADR-037）。

- **README 十二种译文与术语口径统一**（2026-11-08，用户指令）：①新增 `README.<locale>.md`
  十二份（`zh-TW`／`en`／`ja`／`ko`／`ru`／`fr`／`es`／`de`／`ar`／`hi`／`ur`／`bn`），
  `README.md` 顶部加语言选择行，根文件白名单按前缀放行并在 `repository-layout.md` 登记；
  ②术语统一：德语 cancel 改用 `Stoppen`（与 abort 的 `Abbrechen` 区分）、阿拉伯语列标签
  `ID` 与其余目录一致；③Web 样式表逻辑属性不变量测试（`stylesheet_uses_logical_direction_
  properties_only`），保证 `dir="rtl"` 翻转的是布局而不只是文字顺序。译文未经母语者校对
  （ADR-062 已知限制）。

- **界面语言扩展至十三套＋RTL 文档方向（T278／FR-766／ADR-062）**（2026-11-08）：
  ①新增 `zh-TW`／`ja`／`ko`／`ru`／`fr`／`es`／`de`／`ar`／`hi`／`ur`／`bn` 十一套目录，连同
  既有 `zh-CN`／`en` 全部经 `include_str!` 内嵌；②区域标签归一（`zh-HK`／`zh-Hant`→`zh-TW`、
  `ja-JP`→`ja`、未知→`en`）与统一回退链（非英语→英语，英语→简体中文，缺键→键名）；
  ③`is_rtl_locale` 改为按主语言子标签判定，覆盖 `ar-*`／`ur-*`；④Web 直出注入
  `<html lang dir>`（阿拉伯语／乌尔都语 `dir="rtl"`），不含布局镜像；⑤`i18n/po/<locale>.po`
  十三份由 `.github/scripts/i18n-po.py` 派生，契约测试校验双向全等；⑥`cui.status_line` 与
  `cui.compact_done` 的字段名（`status=`／`cursor=`／`switched=`）跨语言固定，脚本消费者不受
  界面语言影响。测试：domain 16 项、web 1 项。译文未经母语者校对，见 ADR-062 已知限制；
  TUI／GUI 镜像单列 T279（未实现，Check 374 未取证）。

- **文档文风门禁与全库治理（T276 附带，用户指令 2026-11-08）**：①新增
  `.github/scripts/check-docs-style.py`，判定禁用词、表情符号与勾叉符号、中文直引号与套话
  （`.yml` 与 `.rs` 注释只查前两项），接入 CI 与本地验证链；②全库清理：禁用词 78 处改
  “通道”、表情符号 181 行改文字、中文直引号 299 处改“”，套话零残留；③
  `docs/matrices/feature-parity.md` 四态由符号改为文字（已实现／部分／预留／不提供），
  `tests/contract/test_frontend_parity.rs` 同步解析与断言。

- **品牌标识四端落位（T277/FR-765，ADR-061）**（2026-11-07，用户指令“把 logo.svg 按规则
  放置，并作为 WHCode 的图标，cli tui 下用 ASCII 图”）：①主标志移到 `assets/brand/logo.svg`
  （仓库根不再保留；`SOURCES.md` 记来源、BSD-2-Clause、SHA-256 与**位图封装结构**：两层
  内嵌 PNG 经两个 `<use>` 偏移叠合）；②新增 `.github/scripts/make-brand-assets.py`，按
  `<use>` 偏移合成后派生 GUI 窗口图标（`crates/whcode-gui/assets/brand/icon-64.rgba`，
  64×64 原始 RGBA，运行期零图像解码依赖）与 Web favicon（`frontend/favicon.ico`，16/32/48
  三帧），`--check` 校验产物与母版一致；③GUI `window::Settings.icon` 接入母版派生图标；
  ④Web 资产白名单由六路径扩为七路径（`/favicon.ico`，原“必须 404”断言同批翻转），
  `index.html` 增 `<link rel="icon">`，`/logo.svg` 等未登记路径仍 404；⑤终端形态：
  `whcode-domain::brand::ASCII_LOGO`（纯 ASCII，47 列×8 行，手工字形而非位图降采样——
  1080×1080 古籍版面降采样后认不出品牌），`whcode doctor` 人类可读输出顶部打印（`--json`
  不打印），TUI 进入全屏前打印一次（stdout 非终端时不打印）并在空态视图显示，放不下时
  只保留显式空提示（不裁切、不顶掉空态语义）；⑥既有四套主题色值、帧渲染与空闲零重绘
  纪律不变。测试：domain 3 项字标契约、TUI 2 项空态字标（既有降级断言不变）、Web 白名单
  断言更新；独立 worktree 中 domain/tui/web 全绿、GUI `cargo check` 通过。

- **工作流改名：`ci.yml` → `platform-verification.yml`**（2026-11-07，用户指令“ci 不能就叫
  ci，必须见名知义”）：文件与 `name:` 同步改名，`measurements` 上传的 artifact 名由
  `ci-measurements` 改为 `platform-verification-measurements`；README 徽章、AGENTS、指南、
  矩阵、工作流注释、`.specify` 宪法与 ADR-013 的复审绑定命令（`gh run list
  --workflow=platform-verification.yml`）等活动引用同批更新；ADR-037 追加改名修订
  记录与映射口径（**历史不回写**：2026-11-07 之前的提交、run 记录、CHANGELOG 与各 ADR
  修订记录中的 `ci.yml` 按新文件名解读）。行为不变，仅命名与文档同步。

- **README 重写为标准开源入口**（2026-11-07）：按社区惯例重排结构（简介、当前状态、
  平台支持、构建与运行、界面入口、文档、参与、安全、许可证），新增 CI 徽章；原第二段
  的平台验收细节收拢为平台支持表，细节链接至 ADR-013/ADR-043 与 compatibility.md；
  纯文档变更，无代码行为变化。

- **检查点浏览（T254/FR-748，ADR-057 批次 B2）**（2026-11-07）：①新增能力面
  `view.checkpoints`（SURFACES＋对等矩阵同批；CUI／TUI 按登记理由排除，GUI／Web 实现）；
  ②app `task::checkpoint_view`：有界列表＋差分摘要三态（空对象／键值对前 4 项＋总数／
  数组项数／损坏显式标注），产物引用数按 `artifact_refs_json`，**回滚能力显式降级**
  （`rollback_supported=false`＋结构化 reason，不伪造可回滚）；③Web `GET /api/checkpoints`
  ＋任务行点选加载（缺参 400／不存在 404）；④GUI 任务行“检查点”按钮＋内嵌面板；
  ⑤修复 web 测试迁移夹具停在 0006 的缺口（补 `0007_json_variant.sql`，测试 schema 与
  生产同构）。测试 2 条（app／web）；Check 353 转勾。

- **B2 后端＋Web：会话目录与任务面板（T253 部分，FR-746/747）**（2026-11-07，ADR-057
  批次 B2）：①app 层新增 `session::session_directory`（标题/ID 子串搜索、最近活跃/
  创建/标题三种排序、活跃在前归档在后的分组；搜索词 ≤128 字符显式拒绝，不静默截断）
  与 `overview::task_panel`（`task_overview` 总览＋有界任务卡片：父链依赖 `depends_on`、
  重试计数原行值、超限 `truncated` 显式标记；store 层新增 `tasks_of_scope` 支持工作区/
  会话两作用域）；②Web `/api/sessions` 接受 `q`/`sort`/`group`（非法值回落默认）并输出
  `group` 字段，`/api/tasks` 增 `tasks` 卡片数组；③前端侧栏增搜索（去抖 200 ms）/排序/
  含归档控件与分组标题，任务面板增依赖缩进、重试计数、`完成 done/total` 进度与截断
  提示；④GUI 侧栏同规则（`apply_session_view` 本地过滤/排序/分组，`session_ids` 同步
  保证选中不漂）＋任务面板按父缩进、重试计数与总览摘要；`ViewSnapshot` 行类型扩
  `archived`/时间戳/`parent_id`（TUI 不消费，渲染不变）；⑤i18n zh-CN/en 同批 22 键。
  测试：app 2 条、web 2 条、GUI 1 条；前端预算达标（app.js gzip 9917 B、DOM index 86）。
  Check 351/352 同批转勾。
- **ADR-059：终态功能路线全量采纳**（2026-11-07，用户指令“批准所有不计成本的，最佳建议方案”）：
  proposal-v3 的 W1—W7 共 45 提案与 D10—D15 全部批准（含默认建议）；裁定口径＝开发 effort 不作
  过滤、产品硬边界零例外（零 unsafe/原生 GUI/本地优先/平台范围不放宽）；D13 批准 NFR-211 修订
  方向（“常驻资源有上限常量＋空闲可回收＋释放测试”），修订落地前 P5.4/P5.5 冻结；批次化入账
  ＝逐批 G1（本 ADR 为路线层 G0 载体）；P1.8/P5.4/P5.5/P6.1 实施前须交 ADR-015 并发档案；
  单条目超预算 1.5× 触发复审。
- **终态功能建议书 v3（research/synthesis/proposal-v3.md，不计实现成本口径）**（2026-11-07）：
  综合四份研究（zcode/better-harness/dsh/synthesis）产出决策菜单——7 主线 45 提案（W1 执行 10/
  W2 评审 5/W3 会话 6/W4 体验 8/W5 平台 6/W6 生态 4/W7 治理 6）＋9 反建议＋D10—D15 决策请求；
  成本总账 230—330 人日（知情不作过滤）；硬边界零例外，PTY/jobs 与 NFR-211 冲突显式升级为
  D13 而非默许。性质＝研究指引，采纳须走 G0—G5；FR-760+ 为提案号段未入册。
  同步：synthesis/README.md 索引指向 v3。
- **DeepSeek Harness × WHCode 功能比较书（research/dsh-comparison/，19 域）**（2026-11-07）：
  DSH 0.2.2-rc.1（commit `fcc0ad4`，2026-11-04，MIT，Node ≥ 24.9，Cordis 全插件框架）源码浅克隆
  `local/dsh-src`（不入库，ADR-045 口径）；产出 19 域报告（A 核心循环—S 资源性能）＋overview＋
  actionable-gaps＋README。核心判定：两种组合哲学——DSH 运行期 Cordis 插件树（profile/bundle/
  patch/HMR）vs WHCode 编译期分层（ADR-045 门禁口径）；40 行能力矩阵＝DSH 领先 20／WHCode
  领先 11／同构 9；当前最大能力差＝压缩的模型生成摘要（DSH `compaction/start|summary|end`＋锁
  vs WHCode 结构折叠仅指针，域 E）。P1 建议：四态审批类型（allowed-once/rejected/cancelled/
  unavailable）、真实摘要生成、失败尝试持久化、单工具超时、usage 锚点计量；反例不采纳：always
  无限重试、运行期插件加载、Electron/SPA 前端、分散式无全局上限。修正既有判定：MCP/技能/
  子代理/压缩折叠/流式重试已从“缺失”转为“已实现”（域 I/H/F/E/K）。证据口径：源码给
  `file:line`（经检索核对），Markdown 引用只给文件路径；未决项逐条留取证方式（各域 §5）。
  文档同步：`docs/guides/repository-layout.md` 示例增补 `research/dsh-comparison/`。

- **ADR-058 条件闭环：turn 拦截安全与并发修正（M2—M5／M9—M11）**（2026-11-06）：
  ①**认证绕过修复（P0）**——`POST /api/llm/run` 的 turn 拦截原先早于
  `api::handle_request_with_llm` 的 `check_auth`/`check_origin`，启用认证时无 Bearer 也能
  触发 turn；现以 `check_request_guards` 前置，失败返回同一错误信封且不 spawn（回归测试
  `llm_run_requires_auth_before_turn_intercept`）。②**并发上限原子化**——`AtomicUsize`
  的 `try_update` 读-判-加不可分割，worker 退出（含 panic）由 `SlotGuard` 归还槽位，关闭
  同 tick 超发（真实上界曾退化为 `MAX_CLIENTS`）。③**busy 语义**——turn 期间触库请求返回
  503＋标准信封（`code=backpressure`、`retryable=true`、`Retry-After`）；`/api/llm/cancel`
  与 `/ws` 握手移到锁判定之前（均不触库），turn 期间取消与订阅可达。④**增量通道有损化**——
  回调改 `try_send`（满即丢并计数），不再在工作线程内阻塞持锁；丢帧以 `llm.loss` 帧公开。
  ⑤**帧归属**——`llm.chunk` 增 `session`/`request_id`。⑥**构造器收敛**——
  `api::turn_request_from_body` 成为 `/api/llm/run` 与拦截器的唯一 `TurnRequest` 构造。
  ⑦`error_response` 增 `Backpressure → 503` 映射。测试 6 条（用例 1—6）；M7 用例 7—11 与
  三指标归档未取得，T251/Check 347 维持未勾。
- **对话流式渲染与历史（T250/FR-741）＋Web 对话页（T251/FR-742）**（2026-11-06，
  ADR-057 批次 B1）：①`TurnProgress` 回调扩展为（累计块数，增量正文）——GUI 对话
  增量呈现、流式缓冲有界（1 MiB 字符边界截断）；②GUI markdown 最小集投影（标题/
  列表/代码围栏/行内码，零新增依赖，渲染行封顶 400）；③GUI 对话历史：消息读取面
  `whcode_app::llm::conversation_tail`（SessionRead 判权、Backward 取尾、not_found
  口径、max ≤ 100）＋历史缓存（turn 运行期零触库）＋最近 20 条渲染；④Web 对话页
  `/chat?session=…`：服务端直出历史尾部（HTML 转义、认证分支不注入数据）、
  `GET /api/chat/tail`（view.chat 判权）＋`chat.js` 渐进增强发送（`/api/llm/run`
  同步语义与 CUI/TUI 一致）、无 JS 只读降级；⑤前端预算审计纳入 chat 资产
  （chat.js gzip 1212 B、chat.html DOM 20）。**剩余项**：WS 逐块增量（serve_loop
  单线程多路复用，需并发设计档案）。Check 346 已取证（CI run `42097323936`）、
  347 待 WS 增量后闭。

- **主题层扩展：zcode-day／zcode-night 新增并冻结，默认主题切换**（2026-11-06，
  T252/FR-739—740、ADR-057，用户批准）：①六套主题齐备（TUI/GUI/Web）——既有四套
  铁律色值（amoled-night/eink-day/eink-night/terminal-green）一个不动；zcode 系精确
  色值冻结于 `whcode_domain::theme_tokens`（单一事实源 FR-740：GUI 直接消费、Web
  `styles.css` 为受校验产物由契约测试逐值对照），提案来源 ZCode `zai-light/zai-dark`
  块（批次 R，`research/zcode-comparison/domain-M2-ui-experience.md` §7）。②**默认
  主题切换为 `zcode-night`**（TUI/GUI/Web 配置默认与服务端非法值回落同步），用户批准；
  `WHCODE_UI_THEME` 与 `ui.theme` 仍可改回任意一套（可见、可改、可撤销）。③`theme.switch`
  循环扩为六套；主题解析错误消息列出全部合法取值。验收：Check 344/345（待 CI 后取证）。

- **四端功能对等：GUI 交互化（ADR-056，用户指令立项并实现）**（2026-11-03）：GUI 从
  只读 v1 升级为交互对等——①新增第 7 视图“对话”（剖面输入 + 提示词 + 发送/取消 +
  最近结果；`run_turn` 同步语义与 TUI/CUI/Web 一致）；②写命令面板：会话 new/rename
  （输入确认）、archive/delete 与清理 purge（**预览→确认两段式**）、任务 retry/abort
  （任务行按钮）；全部经装配根注入的 `CommandExecutor`/`GuiLlmExecutor` 唯一门面，
  未接入显式 `not_supported`；③对等矩阵 9 面 GUI 翻转 `Implemented`（真实锚点）+
  新增 `view.chat` 视图面，`VIEW_COUNT` 6→7，TUI/GUI 穷尽 match 同步；④键盘门控：
  对话/面板场景全局快捷键停用（Esc 取消面板）。登记：ADR-056 立项、ADR-032 GUI 行翻转、
  FR-711/623 修订注记、T244—T247、Check 340—342、tasks 247/checks 342 全绿；
  `gui_business_writes_are_implemented_with_anchors` 等契约测试 10/10。
  **Phase 2（2026-11-05 交付，用户批准）**：turn 后台执行——界面不冻结（`turn_running`
  冻结触库交互、进度/完成/取消可达）；连接共享改 `Arc/Mutex`（Send 前置，行为中性，
  编译期证明 `gui_executors_are_send_sync`）；`run_turn_with_progress` 逐块回调
  （界面呈现“生成中：N 块…”，有损进度）；审计身份 `gui-local`。
- **平台证据收口：三份 ADR 转正、Check 134 转勾、台账全绿**（2026-11-03，run
  `41568982820`）：①ADR-005（SSH 入口）转正——FreeBSD/NetBSD 回环 GO（服务端四项＋
  客户端四项）＋Windows/FreeBSD **真实 sshd 互操作 GO**（`real_sshd_gate`，记录型），
  V-004 跨机归 M7；②ADR-010（DuckDB 原生构建分开验收）转正——FreeBSD 源码构建
  DuckDB 2.0.0＋`store_gate = GO`，NetBSD 上游 `features.h` 缺口经 ADR-013 修订豁免；
  ③ADR-012（`memory_limit` 基线）转正——大载荷实验量化边界（1 MiB 载荷 @192MB 第 312 条
  失败、1024MB 全过），长时由 NFR-204 收口。台账：**missing 0／unobserved 0**
  （exercised 291＋outcome-supported 48＝339）、任务 240/243。②另新增 BSD 量化记录通道
  （`bsd-perf.sh`：FreeBSD 写入 p95 7875 µs、吞吐 3287 条/秒、概览 p95 7930 µs、NFR-207
  p95 9.7 ms，VM/debug 记录口径不参与预算判定）与 CI 证据保全修复（VM 失败时先行保全
  copyback 再由宿主判红，避免“失败即丢证据”）。③NetBSD 本轮红＝runner 磁盘耗尽
  （`No space left on device`）属基础设施，非代码回归。
- **四项平台证据缺口转 GitHub CI（V-004 升级／ADR-012 大载荷／BSD 量化／GUI 探针）**
  （2026-11-03，用户指令“4.1—4.4 全部转 GitHub CI”）：①真实 sshd 互操作验收
  `real_sshd_acceptance_loopback`（`#[ignore]`，bsd-ssh-client.sh 在 BSD VM 显式驱动）——
  对系统自带 OpenSSH sshd（真实进程、独立密钥对、最小配置回退）验证公钥认证/通道执行/
  退出码映射/stderr 捕获/TOFU/显式授权内容回传/超时终止，单独记 `real_sshd_gate`
  （只记录不升门，稳定后再评估）；本机 Windows 实测 GO（真实 Windows OpenSSH sshd 全链路）。
  ②BSD 量化测量记录 `bsd-perf.sh`（FreeBSD/NetBSD job 新步骤）：bench baseline＋概览
  p95＋NFR-207，**记录口径**（VM 共享、debug 构建、不参与 ADR-025 预算判定），NetBSD 无
  libduckdb 时 SKIPPED 如实登记。③`memory_limit` 新增大载荷实验（1 MiB payload × 512 条
  @192MB/1024MB，批次行数 8 防止进程内待写缓冲随 payload 放大）——measurements job 自动
  执行，补 ADR-012“大载荷未测”缺口。④GUI 探针与 Windows 性能预算走既有 dispatch 通道
  （desktop/perf 输入），随本轮代码 dispatch 收证。Gate 纪律：real_sshd 与 BSD 量化均为
  记录型证据，不改变既有硬门禁判定条件。
- **平台定位修订：NetBSD/OpenBSD/DragonFly 仅支持 SSH 远程开发**（2026-11-03，用户指令
  ＋同日追加 DragonFly 同待遇，ADR-013 修订）：三平台定位收敛为**被连入的 SSH 远程开发
  目标**——从 Windows/FreeBSD 以内置 SSH 客户端（FR-611）连入使用，不要求目标机具备
  原生 rust 工具链或原生 whcode 运行。NetBSD 原生 SSH 回环验收 GO 维持为证据；NetBSD
  原生 store/DuckDB 豁免（上游 2.0.0 依赖 glibc `features.h`，Check 22 据此转勾）；
  OpenBSD/DragonFly 节点证据走真实连入取证（V-004 口径，不再等上游 rust）。台账：
  Check 22 转勾（unobserved 1→0），文档同步（AGENTS.md、platform-matrix、
  compatibility、project-status、ssh-acceptance README）。
- **FreeBSD 通道技术债偿还：验收证据落库与四项 Check 回填**（2026-11-03，run
  `41481740766` 硬门禁口径下首次全绿）：ci.yml platform-freebsd 全量构建（含 GUI/bin）＋
  全量测试＋三门（进程组零残留／store 引擎 2.0.0／SSH 回环）＋TUI/Web 冒烟全 GO。
  六平台 SSH 回环验收记录（FreeBSD/NetBSD 双向四项 GO、Windows amd64/ARM64 真实
  TCP 回环协议验收、OpenBSD/DragonFly rust<MSRV 阻塞记录）落库
  `artifacts/ssh-acceptance/`（含 README 索引）；store 门/进程组门/FreeBSD 冒烟落库
  `artifacts/store-acceptance/`。回填：Check 25/96/99/195/336 转勾、T099/T240 转勾
  （Check 22 更新注记保持未勾——NetBSD 新阻塞＝上游 DuckDB 2.0.0 依赖 glibc
  `features.h`，非本仓可修）；unobserved 5→1。前置修复见 v301 平台盲区（ccc2cff）。
- **NFR-204 稳定性判据收口：本机 24h 深检通过，T116/Check 116 转勾**（2026-11-02，
  ADR-025/033）：24h 深检（287 样本、单 PID、release、`event_missing` 全程 0）经
  `analyze-nfr204.py` 程序化判定 verdict=**通过**——`warmup_ols` −0.3551
  [−0.4545, −0.2557]、`phase_aligned` −0.2681 [−0.5785, 0.0412]（95% 上界均 < 0.5 冻结
  预算）、最小可辨斜率 0.0834（24h 窗口成功分辨，5.5h 窗口为 1.129 无分辨力）、线程/
  句柄无持续增长（基线 9/165、末值 9/165，清理周期瞬态回退）；首末斜率 2.8353 判定为
  预热伪影（头 2h 74→144 MB 爬升后平台，稳态后 12h OLS −1.24 与主估计一致）。配套
  ADR-025 修订记录增补（2026-11-02 用户批准）：线程/句柄前置由“全程恒定”改为“无持续
  增长（泄漏信号）“，b_fl 冲突经稳态（后 50%）一致解析为预热伪影时不阻断——冻结值
  0.5 MB/h 与三态阈值不变。脚本新增稳态 OLS 与伪影解析分支，合成序列五态验证全绿
  （单元 5 项 + 通过/前置不满足/违反/冲突保持/伪影解析）。证据：
  `artifacts/nfr204-verdict-24h-2026-11-02.md`（登记）、
  `artifacts/stability-24h-deepinspect-20261101/`（timeseries + verdict + run.log）。
- **MCP 客户端最小集（stdio）**（2026-11-01，FR-736/737、ADR-054、T236—T239）：新增
  `whcode-mcp`（第 15 个成员 crate，领域服务层）——显式配置 `.zcode/mcp.json` 驱动的
  MCP 服务器子进程会话：spawn（最小环境注入 + 显式 env 回填）、initialize 握手
  （2025-06-18，未知版本中止）、newline 分帧 JSON-RPC 2.0 请求配对、30s 默认超时
  看门狗终止进程树解锁（turn 取消令牌同权）、shutdown/Drop 零残留；`tools/list`
  投影为 `mcp__<server>__<tool>` 命名空间工具并入 turn 工具清单（描述 500 字符、
  inputSchema 4 KiB、总预算 64 KiB 三重上限）；工具调用走与内置工具同一条三步登记
  与 `role:tool` 回填，权限面 fail-closed 一律按 SessionCreate 判定；连接失败以
  system 消息显式告示（不静默）。范围：v1 仅 stdio transport（官方规范 2025-06-18
  现行双 transport 之一，“Clients SHOULD support stdio whenever possible”）；
  Streamable HTTP/OAuth 留 P1-7 后续批次。
- **MCP 客户端第二传输：Streamable HTTP 请求-响应**（2026-11-01，FR-738、ADR-055、
  T241—T243）：传输抽象 `trait Transport` 解耦协议层与 I/O（stdio 子进程逻辑迁入
  `StdioTransport`，行为保持无回归）；新增 `HttpTransport`——每请求一次 POST
  （JSON-RPC 帧为请求体）、`initialize` 响应头 `Mcp-Session-Id` 捕获并回带、
  `notifications/initialized` 202、`shutdown` 尽力 DELETE 结束会话（best-effort）；
  超时由 ureq 请求超时承担（默认 30s、上限 600s），取消在请求前置检查（阻塞中的
  请求不可中断，见 ADR-055 §5 复审触发）；config `url` 与 `command` 互斥（https 任意
  主机、http 仅限回环，远程明文拒绝）；范围：本轮不含 OAuth 与 SSE（二者规范可选、
  无首手使用证据，各自留待真实矛盾）。
- **工具系统接线：模型工具调用真实执行**（2026-10-30，FR-725—729、ADR-048、T213—T219）：
  turn 循环内模型声明的工具调用经 store `tool_exec` 三步登记（prepared→running→终态）
  执行内建六件套（read/write/edit/list/glob/grep），结果以 `role:"tool"` 消息回填并
  继续循环；权限面 v1（读工具 SessionRead／写工具 SessionCreate，专用 WorkspaceWrite
  归 P2-1 broker）；工作区路径绑定 fail-closed；FR-724 的 `tool_not_wired` 过渡行为
  已替换（ADR-044 复审触发 1 兑现），Web 端工作区绑定已贯通，`llm run` 从“会说话”
  升级为“会做事”。
- **`llm run` 语义升级为 agent turn 循环**（2026-10-30，FR-718—724、ADR-044、T207—T212）：
  一次 `llm run` 现编排完整 turn（中止/预算检查→消息组装→模型 step→终止判定），迭代
  上限 16；终止原因稳定名（model_finished/iteration_limit/cancelled/budget_exceeded/
  tool_not_wired/error）全部以 `RuntimeTerminated` 事件落 `events` 表，消息轮次落
  `messages` 表（user/assistant/tool，content_ref 直存 ≤1 MiB）；单会话至多一个活跃
  turn；模型声明工具调用而工具未接线时记录 `state=unknown` 证据并显式终止（P0-2 接线
  后替换，ADR-048）。信封 `events` kind 收敛为 `EventKind` 稳定名（旧小写名
  `llm.request_started` 等废弃，契约 app-service.md 已同步）——四端 JSON 信封新增
  `turn_id`/`iterations`/`termination_reason` 字段（0.1.0 未发布窗口内破坏性变更，
  无兼容承诺）。
- **FreeBSD 完整平台证据通道（硬门禁）**（2026-10-31，用户指令；ADR-013 修订）：ci.yml
  FreeBSD lane 移除 `continue-on-error`——pkg 切 latest 仓库并安装 iced/winit 编译期
  X11/字体栈系统依赖（此前 25 个编译错误的根因），全量 `cargo build/test --workspace`
  不再排除 whcode-gui／whcode-bin，三门（进程组／store 2.0.0／SSH 回环）任一 NO-GO 即
  中止，新增 TUI/Web 冒烟（`--exe target/debug/whcode`）。代码级等价：`child_pids`
  非 Windows 以 `ps -eo pid=,ppid=` 实现（撤销“延后”），`test_process_cleanup` 在类
  Unix 以 `sh → sleep ×2` 真两层树执行。验收口径不变（Windows 11 amd64）；性能分位数
  与 GUI 运行时证据显式登记未取得。**2026-11-01 补记（run 41227890594 实测）**：
  `default-features = false` 会把 `iced_tiny_skia` 的 x11/wayland 一并关掉，Unix（含
  FreeBSD）上 softbuffer 0.4.8 无任何后端可用，宏展开报 E0392 未用类型参数编译错误
  （Windows 走内建后端不受影响）；修复为 `whcode-gui` 的 iced 特性显式启用 `"x11"`
  （commit e949459），FreeBSD 通道随此恢复构建。**2026-11-01 补记二（run 41238694183
  实测）**：`iced_winit-0.14.1` 的 `conversion.rs` 对 BSD 目标（freebsd/netbsd/
  openbsd/dragonfly）无条件导入 `winit::platform::wayland::WindowAttributesExtWayland`
  并调用 `.with_name()`——只开 `x11` 时该模块不存在，报 E0432/E0599；启用
  `iced/wayland`（winit 的 wayland 依赖全部 `cfg(all(unix,…))` 门控，Windows 不受
  影响）。**2026-11-01 补记三（run 41243062927 实测）**：`whcode-llm` 的
  `classify_io_error` 未识别 `ErrorKind::ConnectionRefused`，FreeBSD 对已关闭回环
  端口 `connect` 即时报 `ECONNREFUSED`，落入 `Io` 兜底致测试
  `unreachable_endpoint…_is_retryable` 失败（`failure 分类：io`）；修复为将
  `ConnectionRefused`/`NotConnected` 归一为 `TransportFailure::Connect`（与
  `ureq::Error::ConnectionFailed` 同语义），失败分类为 `connect`，Windows 侧
  `timeout` 行为不变（全量 92 例通过）。
- **技能最小集（skills v1）**（2026-10-31，FR-735、ADR-053、T232—T235、Check 328—331）：
  turn 循环扫描工作区 `.zcode/skills/<name>/SKILL.md` 并解析 frontmatter（name +
  description），技能描述以 system 消息注入模型请求（单条截 200 字符、技能数上限 10），
  正文由模型按需 `read_file` 读取；SKILL.md 引用的相对路径文件必须存在且可达（门禁
  强制），坏文件跳过并记 warning，不中断 turn。Check 330 的 turn 注入接线与
  collapsible_if clippy 修复随本批收口（CI run 41197419832 三流水线 success）。
- **子代理编排**（2026-10-31，FR-732/733、ADR-052、T227—T230、Check 323—326）：
  模型经 `spawn_subagent` 工具调用委派子任务，执行器同步嵌套 run_turn（独立
  request_id/turn_id、同一会话落表）；硬上限三重——每 turn 子代理数 ≤ 3、递归深度
  = 1、子 turn 迭代上限继承请求；超限结构化拒绝不中断父 turn；子 turn 事件落父
  会话并以 `role:"tool"` 结果回填父循环，父取消在子 turn chunk 边界生效。
- **工具清单随请求下发**（2026-10-31，FR-734、T231、ADR-048 追加）：LlmRequest 携带
  registry.provider_manifest，openai 兼容族映射进请求体 `tools` 数组（其余协议映射随
  各自能力登记）——此前工具定义从未随请求下发，真实供应商的 tool_calls 依赖该能力。
- **流式生成重试**（2026-10-31，ADR-050、T221—T223）：重试 decorator 包装 Provider，
  safe_to_retry 判据——首 chunk 前失败可重试、已输出 chunk 后失败上抛、非可重试错误
  不重试；`LocalProviderFactory::create` 完成接线。
- **上下文压缩 v1（请求视图折叠）**（2026-10-31，ADR-051、T224—T226）：turn 预算压力
  分支改为折叠一次 `fold_messages_for_budget`（保留锚点与尾部窗口）+ compress_context
  指针 + ContextState 登记，摘要内容可查。
- **构建触发收敛**（2026-11-01 实施，用户指令 2026-10-31）：`build-release.yml` 不再随
  push main 自动构建 release（每次推送都出包太频繁）；交付构建保留 push tag v* 与
  workflow_dispatch 手动触发。门禁与测试仍由 ci.yml 每次 push 运行（ADR-037 口径不变）。

- 宪法修订：新增原则 X“知难行易：任务认知先于手段”（2026-10-29，ADR-049，用户指令“修宪”）：
  从一刻哲学第 21 章 §21.2／§21.4 与四版前言（`file_id 22, block 3—4`、`block 8`；`file_id 41,
  block 52`）提取“知难行易，故而行也变得困难”与“Code is cheap. Show me the talk.”，把任务方向、
  目标、用户真实意图复述、非目标与判据立为开工前置，手段（工具/框架/路径）后置且不得写进需求。
  宪法版本 1.1.1 → 1.2.0（MINOR），Sync Impact Report 记录问题、备选方案、影响范围与迁移计划；
  唯一正文 `docs/guides/knowing-before-doing.md`，落点覆盖 AGENTS、philosophy、yike-philosophy、
  过程/需求/PR 指南、engineering-doctrine 00/01 与五份模板。全局任务适用：`tasks.md` 设
  “全局执行前置”条款（T001—T220），13 个未勾选任务带认知卡标注，已勾选任务不补写（以其来源
  FR/Check/实现记录为最小“知”证据，禁止伪造回填）。新增 `.github/scripts/check-knowing-first.py`
  落点门禁（结构检查，不验语义）并接入 `ci.yml`；账本 T220/Check 316。
- Code Scanning 修正到零告警并立为纪律（2026-10-29，用户指令）：`security/code-scanning`
  46 条 CodeQL 告警（`rust/cleartext-logging` 45、`rust/log-injection` 1）全部修复。
  生产侧两处根因：`ProviderFactory::create` 接收了从未使用的已求值凭据（`_credential`），
  使密钥值跨越装配边界并污染 dyn 派发调用的返回值链路——该参数删除，凭据由传输层自行
  求值（失败时机不变）；`HttpClient` 原先把 `AuthInjection`（含密钥原文）驻留在实例里，
  使经由该对象产生的返回值整体带污染——改为按请求求值、即用即弃。
  测试侧把凭据／会话标识／证书材料派生值从断言消息中移除，只保留静态文案、常量与 bool
  （CodeQL 的敏感来源是命名启发式，`.len()` 计数同样携带污染）。
  首轮修复后复测残留 2 条（`cui_dispatch.rs` 的 CUI 人读输出与 `stream.rs` 的流式汇总），
  根因是求值活动仍在返回值作用域内：装配期 `with_tls` 用 `inject()` 的**结果**做冲突校验、
  请求期把鉴权头值长度计入共享传输状态。二次修复：装配期改用 `AuthScheme` 的声明名
  （`declared_header_names`／`declared_query_names`）做重复校验，凭据只做可用性判定、
  求值结果不外泄；请求期鉴权头只按名字计费（`metered_header_bytes`），值长度不再写入
  传输快照——传输量计量对鉴权头少计其值长度（误差数十字节，口径变化见本条目）。
  新增 `.github/scripts/check-code-scanning.py`（事实源 GitHub API：0 open 为 GO、有告警为
  FAIL、查询阻塞为 BLOCKED）与 `ci.yml` 的 `code-scanning` job（schedule 与手动触发）；
  AGENTS.md §5.2 立“零告警铁律”，标准验证链与 G4 退出判据同步。
- 发布链可重现构建（2026-10-29，ADR-047，用户指令）：同一提交的全新构建在**同一构建环境**
  （同机或同一 CI 镜像，全量 clean 含依赖重编重链）下字节一致。`whcode-bin/build.rs` 支持
  外部注入 `WHCODE_BUILD_STAMP`（合法值透传、非法值告警回退墙钟）；`build-release.yml` 以
  HEAD 提交时间导出 `WHCODE_BUILD_STAMP`（UTC `Z`）与 `SOURCE_DATE_EPOCH` 注入构建与打包；
  `package-windows.py` 由 `SOURCE_DATE_EPOCH` 驱动 `generated_utc` 与 zip 条目时间戳（条目
  属性与顺序固定）；`.cargo/config.toml` 为两个 windows 目标加 `link-arg=/Brepro`（消除
  MSVC 链接器嵌入 PE 头与调试元数据的链接墙钟——第四产物时间源，v0.1.0-m0.2 同提交两次
  CI 运行实测发现并修复）。发布物版本戳语义改为“源码对应的提交时刻”（2026-10-23
  “版本号 = 构建墙钟”的发布路径修订，本地开发仍为墙钟）。范围：跨环境（不同机器/镜像）
  字节一致明确不支持（Python zlib 压缩流与 MSVC 工具链差异，已在 ADR-047 §1 实测归因）；
  发布页 `.sha256` 仍是权威校验和。
- Windows ARM64 构建交付目标（2026-10-28，ADR-043，用户指令）：新增
  `aarch64-pc-windows-msvc` 发布包 `whcode-<version>-windows-arm64.zip`（与 amd64 包同批
  发布，各带 `.sha256`）；`ci.yml` 平台矩阵新增 `windows-arm64` 条目（`windows-11-arm`
  原生 runner：全量测试、SSH 回环、运行时门控与依赖记录），Windows x64 lane 增加 ARM64
  交叉 `cargo check --target`；`build-release.yml` 矩阵改为 debug/amd64、release/amd64、
  release/arm64 三档。预编译 DuckDB 改为 `vendor/duckdb/<版本>/<三元组>/` 多架构布局，
  `fetch-duckdb.py --target`、`package-windows.py --target`、`check-release.py --arch`
  随之扩展。**验收口径不变**：Windows 11 amd64 仍是唯一验收目标，ARM64 结论只作平台证据。
- 注意 **BREAKING**：Windows 下无子命令启动默认进入 **GUI**（`whcode` 等价 `whcode gui`），
  不再默认进入 TUI（2026-10-25，T203）。显式入口：`--tui` 终端界面、`--cli` 命令行、
  `--gui` 与 `gui` 子命令等价；其他平台无参数仍进 TUI。选择器可放在子命令前后，两个不同
  选择器同现按用法错误退出 2；没有可用控制台（CI／管道）时不启动界面，打印提示后退出 0。
- 版本标记修正（2026-10-25，用户批准）：删除不符合约定的正式 Release `v0.1.0`
  （0.1.0 属 M0 工程基线、非发布版本，且 M0 仅按 ADR-016 有条件通过），改为预发布标签
  `v0.1.0-m0` 指向当前提交；预发布标识在 M0 强制验收全部通过后移除。
- 注意 **BREAKING**：`serve --web` 默认启用入站 TLS 与工作区证书库（2026-10-25，
  add-tls-certificate-store，ADR-040／D-20）。默认协议由明文 `http` 改为 `https`
  （每工作区 ECDSA P-256 自签证书，SAN 含 `localhost`／`127.0.0.1`／`::1`／本机名／
  绑定 IP，397 天，到期前 30 天告警），Origin 允许集 scheme 同步改为 `https`。
  新增三档 `--tls <builtin|external|off>`（参数 > 工作区设置 > 默认 `builtin`，
  参数按次覆盖、不回写设置；`off` 为显式明文回退，不被静默改回）。
  新增工作区证书库 `<workspace>/.whcode/certs/`（设置、可编辑内置 Mozilla 根证书副本、
  追加根、种子清单、入站证书链与未加密私钥）、`/settings/certs` 页面与 `/api/certs/*`
  （含同步阻塞 ≤ 2 秒的连通性校验）、能力 `settings.cert.read`／`settings.cert.write`
  与 `tls_config_change` 审计；出站信任两档 `builtin`（默认）／`system`（操作系统证书库），
  两档都叠加 `ca-extra.pem`，任何档位都不关闭链与主机名校验。
  **迁移**：依赖 `http://` 的脚本改用 `https://`（自签证书需 `-k` 或先信任指纹），或显式
  `--tls off`；入站档位与证书变更需重启 `serve --web` 生效。
  **依赖**：新增 `rustls`（直接依赖）、`rustls-native-certs`、`rustls-pki-types`、`rcgen`、
  `x509-parser`、`sha2`（单一 `ring` 提供者，零 `unsafe`）。
  **代价与不承诺**：自签证书默认不被浏览器信任；私钥明文落盘依赖 OS ACL；`system` 档位
  不复用 Windows 吊销与策略；不承诺公网暴露、mTLS 与多用户隔离。真实浏览器握手证据
  **未取得**（归属 T192）；资源证据见 ADR-042（DuckDB 2.0 线程超预算，方案 A 已实施收敛，线程项仍未通过）。
- CI 补齐可机器读取的证据（2026-10-26）：BSD 判据以公开 check-run 注解公布
  `store_gate`／`ssh_loopback_gate`／`process_group_gate`，并写 `*-progress.txt` 阶段证据；
  Windows 侧新增 SSH 回环、TLS 专项与 Playwright tablist 键盘／RTL 验收；长跑改为 release
  剖面并只在 `artifacts/long-run-request-*.md` 变更时触发，摘要以公开注解公布。
- 真实 LLM Provider 核心落地（2026-10-25，T162—T166，ADR-031）：新增阻塞式 `ureq`
  HTTP 客户端（有界流式读取、chunk 序号归一、传输快照、时限／重试／取消）、剖面鉴权
  注入与端点加固、出站信任注入；`http` feature 默认关闭，网络依赖只进装配根。CUI 与 Web
  的 `llm run／cancel` 已接线，TUI／GUI 仍为 `Reserved`（T167 未收口，不宣称四端可用）。
  端到端回环证据 `artifacts/llm-e2e-2026-10-25.md`（不访问公网）；`cargo test -p whcode-llm
  --features http` 77 项通过。
- BSD 回环验收与进程组（2026-10-25）：`whcode-platform` 实现 Unix 进程组终止
  （`configure_child_process_group` + `term_process_group`，零新增依赖），`whcode-runtime`
  补零残留测试；`whcode-ssh` 新增客户端与服务端 `bsd_*_acceptance_loopback`，FreeBSD job
  运行并上传 `ssh-acceptance-freebsd`。BSD 运行证据待 CI；V-004 仍按 ADR-013 延后。
- GUI 线程预算偏差登记（2026-10-25，ADR-042 提议）：DuckDB 2.0.0 单连接打开约 80 线程，
  GUI 空闲实测 88 线程／297—330 句柄，超过 ADR-027 的 24／256；归因为引擎而非界面改动，
  现行预算不放宽，处置待用户批准 ADR-042。NFR-201 主进程空载 RSS 35.69 MB 达标。
- `llm.run`／`llm.cancel` 四端接线收口（2026-10-26，T167，ADR-032 修订记录）：TUI
  新增 `L`／`C` 键位（剖面名→提示词两步输入、请求 ID 输入），经 `llm_provider::TuiLlmExecutor`
  真实编排（与 CUI/Web 同一 `whcode_app::llm` 入口，连接与 TUI 写执行器共享同一条
  工作区连接）；登记表 TUI 格翻转为 `Implemented`，矩阵 feature-parity.md 同步——
  三端 CUI／TUI／Web 均已接线（同步等待完成，同语义），GUI 保持 `GUI_READ_ONLY_V1`
  排除。`cargo test -p whcode-tui` 69 项（含键位测试 2 项）。
- GUI 线程配置收敛（2026-10-26，ADR-042 修订记录，方案 A 批准实施）：判别实验确认
  DuckDB 2.0.0 受支持的 `async_threads`（默认 64）是线程膨胀主因（原“与 db.threads 无关”
  结论不完整）；产品装配、长跑夹具与基准夹具同步 `SET async_threads = threads`。
  GUI 空闲线程 88→28、句柄 297—330→233、私有内存 61→约 44 MB，NFR-210 同夹具复测
  4 625.5 条/秒达标（`artifacts/adr042-bench-after-async-threads.json`）。FR-712 线程判据
  仍未通过（28 > 24，剩余为 worker 池），后续路径：全局 threads=1（须 NFR-210 同夹具
  复冻结）或进程拆分（新 ADR）。
- 四端界面现代化（2026-10-25，modernize-ui-visual-language，ADR-041）：确立终端族（CUI／TUI）与
  应用族（Web／GUI）两套视觉语法，不引入第三色值、渐变、阴影与新增动效。
  TUI 改为三区布局（顶栏／左导航栏 + 列对齐主面板／键位提示栏，CJK 按 2 列截断）；CUI 的
  `session list/show`、`task show`、`context budget`、`spec status` 改为对齐记录／表格（交互终端
  下允许粗体/弱化，**不输出颜色**；管道与 `--json` 恒为纯 ASCII）；Web 改为吸顶应用栏 + 七项
  ARIA tablist（roving tabindex）+ 内容/元信息两栏 + 常驻状态栏；GUI 改为可点击侧栏 + 顶栏
  会话 + KPI 条 + 底部状态栏（仍只读、无定时器）。前端预算脚本新增 DOM 起始标签 ≤ 2 000 与
  `innerHTML`/`outerHTML`/`insertAdjacentHTML` 禁令（FR-618）。
  **展示层变更**：CUI 人类可读文本、TUI 布局与标题/页脚词条随之改变；`--json` 字段集合、错误
  信封四字段与退出码**不变**。依赖人类可读文本抓取的脚本请改用 `--json`。
  证据：`artifacts/ui-modern-2026-10-25/`；主账本新增 T193—T202 与 Check 289—298。GUI 资源采样、
  主进程 RSS 与 Web 运行时冒烟因并行未提交的 cert/TLS 工作阻塞，登记为未取得。
- 构建与发布迁入独立矩阵 CI（2026-10-25，ADR-039）：新增 `.github/workflows/build-release.yml`
  （`profile: [debug, release]`）；debug 做工作区锁定构建与依赖记录，release 做发布构建、打包
  安装验证、SHA256、TUI/Web 冒烟并上传既有 artifact 名称；tag `v*` 时创建/更新 GitHub Release
  （版本不一致即失败、预发布标 prerelease、重跑 `--clobber` 幂等），写权限仅限发布作业。
  `ci.yml` 删除构建与发布步骤，保留门禁与测试。主账本新增 T183/Check 273，已由
  build-release run 40153942736 与 ci run 40153942697（五平台 + measurements 全绿）取证通过；
  tag 发布路径未实跑。
  迁移：`deps-windows`、`whcode-windows-amd64`、`install-verify-windows-amd64`、`smoke-evidence`
  改从 build-release 工作流获取，名称不变。
- 注意 BREAKING：CUI 保留命令（`run`、`events show`、`spec next/validate/analyze/converge/force-advance`、
  `runtime status/enable/disable/install`）退出码由 50（invalid_state）改为 **55（not_supported）**；
  依赖退出码的脚本按 55 判“端未提供”，按 404 判“路由不存在”（FR-620，ensure-frontend-parity）。
- 四端对等与差异登记（2026-10-24，ensure-frontend-parity，ADR-032/D-17）：
  `whcode-app::surface` 能力登记表（54 条 SSOT）+ 四端 surface_map 清单 + 对等契约门禁
  `tests/contract/test_frontend_parity.rs`（三向一致 + 负向自测）；统一 not_supported 语义
  （CUI 退出码 55、Web 501 JSON、未登记仍 404）；CUI 补 `context budget` 与 `runtime list`；
  Web 补 `/api/context`、`/api/diff`、`/api/events/export` 与四套主题（data-theme +
  ?theme=/选择器运行时切换）与语言链（ui.locale → WHCODE_UI_LOCALE → LANG/LC_ALL → zh-CN）；
  TUI 补写操作（n/m/d/A、R/X、p 两段确认，经 `whcode-app::commands` 门面）、`t` 四主题循环
  与游标在线可见（≥1000ms 低频 O(1) 检查，推进才重绘）；GUI 只读面契约断言。
  证据：`artifacts/frontend-parity-2026-10-24/`。
- 收口（2026-10-24，T181）：
  1. `docs/matrices/feature-parity.md` 已由 14 行手工快照重写为 54 行逐条受校验表（GUI 列
     齐备），门禁逐行比对状态、类别、效果、理由码与里程碑，并新增篡改符号／理由码的负向
     用例——原“GUI 列逐行重写”的退出条件达成。
  2. FR-619—625 已转正主账本：`tasks.md` 登记 T168—T181、`checklist.md` 新增 Check 264—271；
     计数 FR 93／任务 181／Check 271，`check_counts.py` 与 `traceability.py` 全绿——原
     “编号冲突待协调”的退出条件达成（T162—T167 为并行变更 `add-real-llm-provider` 的
     占位任务，未勾选）。
- 收口（2026-10-25，T182／ADR-038）：`session.archive` 的确认与审计口径冲突关闭
  （原“已知未完成第 3 项”）。裁决为**不放宽契约**：四端统一“预览→确认”（CUI 默认 dry-run、
  `--yes` 执行；TUI `A` 两段确认；Web 缺 `confirm` 只预览；GUI 只读排除），
  `whcode-store::set_archived` 在同一事务写 `session_archive` 审计（`detail_json` 含方向、
  更新数与会话清单，100 条截断）。TUI 暂无反归档键，已在 ADR-038 登记为已知不对称。
  注意 BREAKING：`whcode session archive` 由“直接执行”改为“默认预览、`--yes` 执行”
  （与 `session delete` 同构）；依赖旧行为的脚本须显式加 `--yes`。证据：
  `ADR-038-session-archive-confirmation-and-audit.md`、Check 272、`cargo test` 相关用例。
- 收口（2026-10-25，ADR-031 补录）：`add-real-llm-provider` 的网络依赖与凭据边界入库
  `docs/adr/ADR-031-llm-provider-network-and-credentials.md`（原“已知未完成第 4 项”）。
  记录：网络依赖只进装配根、`http` feature 默认关闭、默认不联网、`https` 强制与回环明文、
  凭据仅环境变量／仓库外文件、超时 10 s／120 s／300 s、流帧有界、重试策略（未实现）。
  同时修正：`http/protocols.rs` 与 `http/errors.rs` 原未在 `mod.rs` 声明（14 个测试从未编译），
  已接线并修复一处字符字面量类型错误；注释中引用的幻影 FR-209—214 与 `161.x／162.x`
  小节号改为既有 FR-201／203／206／207／208／616、NFR-213／215 与 ADR-031。
  实测：同一代码三次 release 构建（带／不带 feature／还原）均为 21 124 096 字节，
  当前无调用点故体积增量为 0；接入调用点后必须重测。**进展（2026-10-25）**：T162—T166
  已交付（真实 HTTP 客户端与回环端到端）；T167 的 CUI／Web `llm.run`／`llm.cancel` 已接线，
  TUI／GUI 仍为 `Reserved`，四端完整可用未完成。

- DuckDB 2.0.0 升级与功能适配（2026-10-24，ADR-034）：**引擎 2.0.0 LTS + crate 1.20000.0，事件载荷改 VARIANT**。
  - 官方 Windows 资产改为 `duckdb-shared-libs-windows-amd64.tar.gz`（SHA256 `2b831691…b95f`）；
    `fetch-duckdb.py` 改为先校验 SHA256、再拒绝绝对路径与 `..` 的 tar.gz 安全解包；
    `.cargo/config.toml` 指向 `vendor/duckdb/2.0.0`，7 个清单精确锁定 `=1.20000.0`。
  - schema 升至 v6：`events.payload_json` 由 `TEXT` 改为 `VARIANT`，写入走
    `CAST(? AS JSON)::VARIANT`，读取/导出走 `CAST(CAST(payload_json AS JSON) AS VARCHAR)`；
    `stage_artifacts.content` 与原型表 `m0_events` 保持 `TEXT`。
  - `session_overview` upsert 改为 `MERGE INTO`；数据修改 CTE 经 A/B 实测无收益，不采用。
  - 工作区连接显式关闭 `autoinstall_known_extensions`、`autoload_known_extensions`、
    `allow_community_extensions` 与自定义扩展仓库，避免查询触发联网安装；`enable_external_access`
    保留以支持导出/导入。
  - 项目处于开发期，**不承诺读取 1.5.6 旧库，不提供降级或格式转换**；旧库删除或重建即可。
  - 审计证据见 `artifacts/duckdb-2.0-audit-2026-10-24.md`；BSD 平台结论不变（继续阻塞/延后）。

- 注意 BREAKING：测试统一入口与 CI 合并（2026-10-25，ADR-037）：
  - `platform-matrix.yml`、`stability.yml`、`action-version-audit.yml` 合并为
    `.github/workflows/ci.yml`：门禁、五平台矩阵、全部功能测试、短测量、TUI/Web 冒烟、
    `workflow_dispatch` 桌面入口与每周 action 审计集中在一份工作流；
    5.5 小时长跑保留在 `.github/workflows/long-run.yml`。
  - EOL 审计、NFR-201/202/205/206 真实进程测量与测试进程资源测量迁入
    `.github/scripts/`（`check-eol.py`、`benchmarks/measure-nfr-budgets.py`、
    `benchmarks/measure-resources.py`）；`local/` 不再保留同名副本，只作复现与排障。
  - 测量 job 只在 push `main` 与手动触发运行（PR 不跑），每周一 schedule 只做 action 审计；
    桌面型测试按 headless／虚拟显示口径记录，不替代 V-003 真实控制台人工证据。
  - **CI 已实跑**：首轮 run 40118942627 的 Windows job 通过；`measurements` 因共享 runner 上
    NFR-207/209 未达冻结预算、NFR-202 夹具缺 Python `duckdb` 而失败。处置：性能预算与测试进程
    RSS 移入 `perf-budget`（仅 `workflow_dispatch` 且 `perf=true`，预算值不变）；`measurements`
    安装 `requirements-dev.txt` 中的 `duckdb==2.0.0`。run 40126145778 全绿（五平台与
    `measurements`；NFR-201 中位 31.27 MB、NFR-202 中位 35.51 MB、NFR-203 增量 1.31 MB）。

- 证据补遗（2026-10-25，T181 复核）：
  - 真实 Firefox 运行时三取证以独立脚本、独立夹具（`seed_web_demo` 的 6 条事件）重跑，结论与
    2026-10-24 首轮一致：hidden 3 s 内 API 请求 0／DOM 变更 0／rAF 0；还原后单批 6 次请求全部
    200、其后 ≈1 Hz 续拉；两轮挂起／恢复后游标恒为 6、事件恰 6 条；reduced-motion 两分支与禁用
    GPU 20 轮最小化／还原下 `canvas`／`getContext`／rAF 均为 0。证据
    `artifacts/web-runtime-2026-10-25/`。
  - 远端 CI 逐 job 结论归档至 `artifacts/frontend-parity-2026-10-24/close-gates.md` §8：
    run 40118942627（五平台 success，仅 `measurements` 失败）与 run 40126145778（全绿）；
    补遗提交 `eaced3f` 自身由 run 40129632158 覆盖（页面状态 Success）。
    该 run 的 NFR 读数标为二手（匿名读取 job 日志受限），不作为本机复核结论。

- 注意 BREAKING：JSON 语义列全面 VARIANT 化（2026-10-24，ADR-036，schema v7）：
  - `tasks.acceptance_json`、`stage_artifacts.refs_json`、`session_overview.by_stage_json`、
    `checkpoints.delta_json`、`checkpoints.artifact_refs_json`、`audit.detail_json` 由 `TEXT`
    改为 `VARIANT`；`stage_artifacts.content` 与原型表 `m0_events` 仍为 `TEXT`。
  - 写入统一 `CAST(? AS JSON)::VARIANT`，读取/导出统一 `CAST(CAST(col AS JSON) AS VARCHAR)`；
    `delta_json` 64 KiB 与 `artifact_refs_json` 条目上限仍在文本层校验，非法 JSON 与顶层
    JSON `null` 入库前拒绝。
  - **文本归一化**：VARIANT 读回会去除多余空白并排序对象键，导出与断言按 JSON 值比较，
    不再保证逐字节相同；开发期不保留 v6 双读。
  - `MERGE` 复核：仅 `session_overview` 为 upsert，其余 `ON CONFLICT DO NOTHING` 不改为 MERGE；
    数据修改 CTE 在 `purge` 场景 A/B 仍无收益（+0.83%），不采用。
  - `variant_type`/`variant_keys`/`variant_extract` 进入健康断言与迁移验证；动态键路径
    （事件摘要、redaction）经评估不采用 SQL 下推。证据：`artifacts/duckdb2-usage-2026-10-24.md`。

- 稳定性窗口改为 5.5 小时（2026-10-24，ADR-033）：**24/72 小时长跑改为 5.5 小时以适配 GitHub CI**。
  - 新窗口 19 800 秒、300 秒采样（约 66 样本），NFR-204 仍按 ≤ 0.5 MB/h 判定；24/72 小时
    深检保留为可选 self-hosted／本机运行，不再作为 CI 门槛。
  - 新增 `stability-long-run`（仅手动触发，`timeout-minutes: 355`＝330 min 长跑 + 25 min 准备），
    产物 `timeseries.jsonl` 与 `run.log` 归档；`run_stability.sh` 默认窗口与采样间隔同步为 5.5h／300s。
  - 文档与账本同步：spec §11.5/NFR-204/SC-020、T116、Check 116、compatibility、README、
    ADR-025 修订记录；**不得表述为 24/72 小时已验证**。

- 目录结构整理批次（2026-10-24）：**`script/` 更名 `local/` 与隐藏目录登记**（用户批准，不计成本）。
  - `script/` → `local/`：与 `.github/scripts/`（入库门禁）消除“script vs scripts”一字母混淆；
    本地目录语义与 repository-layout 五类分层的“本地”一致。引用同步：AGENTS、repository-layout、
    五份指南、CONTRIBUTING、spec 活引用、`.gitignore`、`test_layout.rs` 白名单与 `.py` 豁免条件、
    `clean.py`（`--scope local`，`script` 保留为别名）。历史取证文字中的 `script/` 引用按当时事实保留。
  - `.specify/` 登记：spec-kit 工具配置入库（21 文件）此前无归属，repository-layout 增
    “治理（工具配置）”行；隐藏目录不入布局门禁检查范围（既有设计）。
  - `.screenshots/` 显式进 `.gitignore`（与既有本地工具目录规则对齐）。
  - 合并并行会话在更名交叠期新建的脚本（`fetch_ci_logs.py`、`check_netbsd_run.py` → `local/`）。

- CI 测试与 action 版本铁律（2026-10-24）：**BSD 测试随 main 自动运行；action 固定最新 SHA**。
  - FreeBSD/NetBSD 工作流增加 `push: branches: [main]`：在 vmactions VM 中真实运行
    `cargo check`、不依赖 libduckdb 的包级测试与依赖记录；DuckDB 原生构建保留为显式
    Go/No-Go（失败属 R-01 证据，不使 job 变红）。OpenBSD/DragonFly 无原生测试，保持手工占位。
  - ADR-013 修订记录：BSD CI 自动运行**不改变验收范围**——唯一验收目标仍是 Windows 11 amd64，
    BSD 结果只作平台证据，不进入验收结论。
  - 铁律（AGENTS.md §5.1）：所有 `uses:` 必须为**最新 release 版本 + 固定 commit SHA**
    （`owner/repo@<40 位 SHA> # vX.Y.Z`）；`ci/action-versions.json` 为唯一事实源，
    `ci/check-actions.py` 每次 CI 离线校验，新增每周 `action-version-audit` 联网复核；
    Dependabot 的 Actions PR 必须同步清单。
  - 当前版本：checkout v7.0.1、upload-artifact v7.0.2、freebsd-vm v1.5.9、netbsd-vm v1.5.2。

- Check 47 收口批次（2026-10-24）：**修正数据集夹具缺陷并复跑 NFR-203**。
  - `tests/fixtures/gen_dataset.rs` 以绝对事件数作循环上界，同一库第二次生成时第二个会话
    实际 0 条事件；ADR-025 原“0.32 MB（10 万事件 ×2 会话）”的测量因此失真。改为
    `seq_base + events` 作为上界。
  - `nfr203` 直接断言 10 万事件会话的加载面：尾部恒 `SWITCH_TAIL_LIMIT`、`tail_complete=false`、
    游标覆盖最新事件、尾部只属目标会话、概览行存在；复跑最大 RSS 增量 **3.18 MB ≤ 10 MB**
    （同日另一复跑 1.16 MB），通过。ADR-025 冻结值不变，仅更正证据并留修订记录。
  - 证据：`artifacts/check47-switch-100k-2026-10-24.txt`。账本 Check 47 转入通过（248/12）。

- 长跑采集批次（2026-10-24）：**进程资源快照与 T116 单进程采集器**（24 h 数据未落地，任务不勾选）。
  - `whcode-platform` 新增 `ProcessStats`／`process_stats`（CPU 累计、线程、句柄；非 Windows
    返回结构化错误，不以 0 冒充），供 §11.5 时间序列采样。
  - 新增 `tests/stability/test_stability_run.rs`：单进程持续负载 + 自采样逐行追加 JSONL，
    覆盖 RSS／CPU／线程／句柄／库与 WAL 大小／事件缺失／failed 任务／三类延迟；写者队列深度
    与最老队列项年龄显式 `null` 并附原因。`run_stability.sh` 重写为带时间戳目录与 30 s 冒烟。
  - 上一轮 24 h 长跑作废（短命负载进程、RSS 斜率不可归因、中途编译失败导致产物未落盘）。

- NFR-204 本机长跑序列（2026-10-25）：**12 h 单进程采样落盘并出斜率分析**（T116／Check 116 仍不勾选）。
  - 序列落盘于 `artifacts/stability-24h-20261024-150204/`：12 个样本、单 PID 12392、间隔 3 600 s、
    debug 构建；RSS 斜率三口径均为负（−0.611／−1.855／前 5.5 h −3.954 MB/h），线程恒 17、
    句柄恒 172，`event_missing` 恒 0，清理路径生效（插入 1 536 600／删除 1 500 100）。
  - 进程在 12.0 h 处被外部终止、无 `kind:"summary"` 收尾行，采样间隔不合 ADR-033 的 300 s，
    且为 debug 构建——仅作候选证据（`nfr204-analysis.md`）；`long-run.yml` 的 5.5 h
    CI 运行仍是启用门槛（ADR-037）。

- 四端对等立项（2026-10-24）：**ADR-032 与预留需求 619—625、统一 `not_supported` 语义**。
  - 新增 ADR-032（四端对等五维判据、四态登记、差异理由码），ADR-009 追加修订记录，
    D-17 入决策台账；spec 预留编号 619—625（不计入 FR 计数，正式登记由收口任务统一更新）。
  - 契约同步（交付前不生效）：登记表为单一事实源；预留／排除能力返回 `not_supported`
    （CUI 退出码 55、Web HTTP 501），未登记路径仍 404；`context budget` 命令与 Web 501 语义、
    事件导出复用同一脱敏路径写入契约；CHANGELOG 标注 50→55 属 BREAKING。
  - 文档标注目标口径（TUI §8、Web 部署 §4.1、ui-design §3.1、矩阵 GUI 列占位），**交付前
    不得按已实现使用**；实现任务 T168—T181 尚未落地。

- Web 运行时取证批次（2026-10-24）：**真实 Firefox 最小化/动效/GPU 三项取证，修复挂起机 focus 竞态**。
  - `suspend.js`：`focus` 事件在 `document.hidden` 为真时不再恢复挂起状态（可见性优先）。
    实测最小化时可能残留 `focus`，旧逻辑会把状态机误拉回 Active，hidden 期间继续轮询（FR-617）。
  - 取证：本地 Firefox 155 + Marionette 驱动真实窗口（Playwright/Chromium 默认参数强制页面
    保持 visible，无法取证）：hidden 3 s 内 `/api` 请求 0、DOM 变更 0、rAF 0；还原后单次恢复
    批次（tasks/status/events 各 1 次，均 200）并按 ≈1 Hz 续拉；两轮挂起/恢复后游标恒为 3、
    事件日志恰 3 条无重复无丢失；`prefers-reduced-motion` 两分支实测（reduce 无 150 ms 定时器；
    no-preference opacity 0.6 → 清空且恰一次 150 ms）；禁用 GPU/软件渲染下 20 次最小化-还原全部
    hidden→visible，canvas 0、getContext 0、异常 0。
  - 证据：`artifacts/web-runtime-2026-10-24/`（report.json、visible.png）；临时脚本与浏览器
    配置目录已清理。账本：Check 220/227/228 转入勾选，现状 **247 通过 / 13 未通过**。
  - 说明：取证时并行会话的未提交 `whcode-llm` 改动使 `cargo build` 不可用，前端三资产经同源
    代理取自仓库源码（API 与页面仍由真实后端服务）；构建恢复后须用真实二进制复跑。

- Check 97／229 收口批次（2026-10-24）：**SSH 客户端默认无任意 Shell；Web 无 JS 只读快照服务端直出**。
  - SSH 客户端（Check 97）：`SshTarget` 新增 `allow_shell`（默认 `false`）；校验阶段默认只放行
    首 token 为 `whcode`／`whcode.exe` 的远端命令（含绝对路径与 Windows 路径），其余命令返回
    `PermissionDenied` 且不产生任何登记副作用；显式 `allow_shell` 是独立权限，意图登记携带
    `allow_shell`、结果 `note` 前缀 `shell-granted（显式授权）：` 供审计追溯（FR-608/611）。
  - 服务端回归修复：`authorized_keys` 行带注释、客户端上送公钥不带注释时，`PublicKey` 结构体
    相等（含 comment）会误拒真实客户端（系统 OpenSSH 冒烟实测命中）；改为按公钥指纹
    （`SHA256`，只覆盖公钥数据）比较，并补回归测试。
  - Web（Check 229）：`assets::render_index` 把只读会话快照（最多 50 个）服务端直出到模板内唯一的
    `<!-- WHCODE_INITIAL_VIEW -->` 的 `<noscript>` 块；数据库文本统一 HTML 转义，查询失败渲染
    可见错误而非“错误的空”，空列表显式写“当前没有会话”，超过上限（50）写明“列表已截断”
    （多取一条区分“恰好 50 条”与“被截断”，不静默切掉）；`GET /` 与 `/index.html` 经
    `index_response`（`list_sessions` 只读能力）返回 `no-store` 页面；**认证模式不注入数据**
    （ADR-022：浏览器导航无法携带 Bearer 头，直出会绕过认证边界），只给无 JS 说明。
  - 证据：`cargo test -p whcode-ssh` 45/45（新增 3 例命令策略与授权标记）、web 39/39（新增 6 例
    直出、转义、截断与认证边界）、bin 43/43（新增 3 例装配）；真实 `serve --web` 实跑 7 项判据全部为 true
    （`artifacts/web-nojs-check-2026-10-24.json`，含端口、判据与 `<noscript>` 片段；临时脚本按规则回收）。
    账本：Check 97/229 转入勾选，现状 **244 通过 / 16 未通过**。

- SSH 服务端批次（2026-10-24）：**M7 服务端落地（russh）+ 主机密钥信任接入 + 四处测试缺陷修复**。
  - 服务端：`whcode-ssh` 新增 `server.rs`／`policy.rs`／`adapter.rs`／`hostkey.rs`／`trust.rs`，
    基于 `russh 0.64.1` 实现**仅 Ed25519 公钥认证**（`<workspace>/ssh/authorized_keys`）、
    每连接独立会话上下文（通道上限 8）、pty-req／window-change 记录并随命令传给执行器、
    断连经 `Drop` 归还计数并写审计；`serve --ssh` 默认仅回环、OS 分配端口，启动打印实际地址。
  - 受限入口：`sessions`／`session show|new`／`tasks`／`task` 白名单，默认拒绝任意 Shell；
    Shell 需 `allow_shell` 开关**且**调用者在 `shell_actors`，判定带能力校验与结构化错误码，
    拒绝与授权均写审计（FR-608）。交互式 PTY 不实现（属 M8），`shell_request` 一律拒绝。
  - 单写者：装配根只 `open_workspace_db` 一次并把连接移交单线程执行器（有界队列 64 +
    一次性回执 + 30 s 超时）；3 个并发会话全部经同一连接落库（ADR-005／C-03）。
  - 主机密钥：客户端接入 known_hosts 风格信任文件（TOFU，首次记录并打印指纹供人工核对，
    不匹配结构化拒绝且不改写信任文件，不可读 fail closed），结清 ADR-005 未决条件③。
  - 测试缺陷修复（复核发现，均为未提交实现内的缺陷）：① known_hosts 断言在第三次覆写后
    才取样，改为在首次/二次连接后取快照；② 有界队列测试在单线程运行时无法确定性填满且
    失败时闸门未开导致 `Drop` 永久 join——补 `yield_now` 与闸门守卫；③ 输出截断用例
    `copy_from_slice` 长度不匹配；④ `session new` 标题被 `split_whitespace` 折叠内部空格，
    改为“取剩余整行、只去首尾空白”。
  - 账本：T096—T098 勾选、T099 维持未取得（BSD 延后）；Check 98（单写者）与 182
    （默认无 Shell，服务端口径）转入通过，Check 97 登记客户端任意命令面缺口；
    `cargo test -p whcode-ssh` 41/41 通过。

- 流程收敛批次（2026-10-24）：**第四类（流程性）与第六类（文档治理）八项 Check 收敛**。
  - 转入通过 5 项：Check 90（Web 写命令交付取证，api 33 测试）、184（提交粒度等价抽查，
    发现并修复 2 处能力矩阵缺口——GUI 主题与 `font` 命令）、217（批次级完成记录等价 §15）、
    249（check_counts.py 修复声明解析后全绿）、124（quickstart.md 全流程实跑，
    `artifacts/quickstart-run-2026-10-24/`：M0—M2/M6/M8 通过，未实现步骤显式失败取证）。
  - 注记更新维持未通过 3 项：Check 3（无 git 远端，CI 运行证据结构性阻塞）、109（Windows
    残留断言已补，BSD M7）、134（三 ADR 部分批准的未决项均有处置，字面转正待 BSD）。
  - 门禁修复：`ci/check_counts.py` 只断言时间序最后声明（复核记录历史口径不再误报）；
    `feature-parity.md` 同步 Web 写命令与 theme/font 条目；process 指南计数口径 158/260。
  - 现状：**240 通过 / 20 未通过**（Check 1—260）；未通过项全部为外部条件阻塞
    （BSD/M7/长跑/预算冻结流程），无实现缺陷。

- 工作区清理机制批次（2026-10-24）：**`ci/clean.py` 四 scope 清理机制**（T158，Check 260）。
  - 理论依据：构建可再现性（target/ 可由源码+锁文件再生，删除零信息损失）、源码—产物
    分离、白名单优于黑名单、不可逆操作门禁（dry-run 默认 + `--apply` 显式）、证据留痕。
  - 范围：`target`（cargo 产物）／`temp`（系统 TEMP 下 `whcode-*` 测试残留）／
    `stray`（仓库内垃圾模式，git 跟踪文件恒排除）／`script`（一次性脚本与运行日志）。
  - 保护：凭据（`sensenova.env`）、AGENTS 验证链工具、sacred 考据数据与配套脚本在
    `KEEP_ALWAYS` 显式保留；30 分钟活跃窗口与 cargo/rustc 进程检测跳过使用中对象。
  - 规则更新（用户 2026-10-24）：`script/` 由“保留不清理”改为“按机制回收”。
  - 首次执行释放 ≈55.9 GiB（target 50.7 GB＋TEMP 残留 5.2 GB／2516→30、
    script 150→11）；执行中修复两处实现缺陷（Python 3.14 rmtree onerror 弃用、
    证据报告键缺失），过程记录 `artifacts/clean-run-20261024-summary.json`。

- 安全加固复查（2026-10-24）：**T123 五域复查通过**（任务书 §10、Check 123）。
  - 复查记录产物 `artifacts/security-review-2026-10-24.md`：脱敏默认、权限白名单、
    最小环境、审计保留、Web/SSH 边界逐域以“文件:行号 + 测试名 + 失效条件”取证。
  - 最小环境（新）：`worker::apply_minimal_env`——子进程默认只继承 8 项系统级白名单
    （PATH/PATHEXT/SystemRoot/SystemDrive/COMSPEC/TEMP/TMP/NUMBER_OF_PROCESSORS），
    `env_clear` 禁用完整继承，凭据剥离二次过滤；真实子进程测试验证非白名单父变量
    （USERPROFILE）不继承、`WHCODE_` 前缀永不透传。
  - 审计保留（新测试）：审计行不随会话 TTL 清除、导出不携带 audit 表
    （§10.3 默认策略成文）；管理员显式保留策略配置面显式标记未实现。
  - 显式登记缺口 2 项（OS 级配额、审计保留配置面），均写明退出条件。

- 性能测量战役（2026-10-24）：**T115 按冻结预算完成热点测量与优化**（ADR-025、NFR-201—210）。
  - 测量：`tests/stability/test_nfr_budget.rs`（NFR-207/209 常规回归；NFR-203/206 为
    `#[ignore]` 测量夹具）+ `script/measure_nfr_budgets.py`（真实产品进程采样，
    纪律字段齐备）→ `artifacts/nfr-budget-report.json`。七项候选预算全部实测达标：
    NFR-201 空载 RSS 23.12 MB、NFR-202 活跃 27.33 MB、NFR-203 切换增量 0.32 MB、
    NFR-205 TUI 空闲 CPU 0.0%、NFR-206 限速流式 0.682%、NFR-207 切换 p95 12.9 ms、
    NFR-209 单页 p95 19.8 ms（数值与样本数见 ADR-025 冻结表）。
  - 优化：NFR-209 同夹具实测 p95 40.8 ms 超标（预算 30 ms）——EXPLAIN 热点定位为
    DuckDB 多列 top-k 的 SEQ_SCAN（ART 索引不参与）；`events_page` 改为两阶段
    （仅 seq 窄列 top-k + seq 范围整行回取），同夹具 p95 40.8 → 19.8 ms，逐行语义
    一致（104 项 store 测试与翻页契约回归通过）。未修订预算。
  - 测量方法缺陷修正留档：NFR-205 需 FreeConsole/AttachConsole 到子控制台注入按键；
    NFR-206 须采样测试可执行文件本身而非 `cargo test` 包装进程（否则采到 0.0%
    歧义信号）。

- GUI 终端绿主题批次（2026-10-24）：**新增第四套主题 `terminal-green`**（T157，FR-713 修订）。
  - 色值：纯黑 `#000000` 底（OLED 兼容，可完全关断像素）+ 荧光绿 `#00FF00` 字
    （CRT P1 风格，2026-10-24 用户新增并确认“黑色兼容 OLED”）。
  - 配置体系统一四套：`whcode-tui::Theme` 与 `whcode-gui::GuiTheme` 均加
    `TerminalGreen` 变体（`ui.theme`／`WHCODE_UI_THEME` 可选值扩展；
    FR-612 的“TUI 三套”为下限）；GUI `t` 键循环扩为四套、四步回原位。
  - 判据口径修订（FR-713）：中间灰判定改为**无彩色真灰**（R=G=B 且亮度 32—223）——
    原亮度口径会把彩色前景的正文全部计入（`#00FF00` 亮度 ≈150）；单色前景三套的
    历史记录在新旧口径下数值一致，`terminal-green` 以截图只出现精确两色为主判据。
  - 探针加固：窗口句柄出现 ≠ 应用就绪——标题非空且连续两次采样一致才注入按键
    （修复冷启动时按键全部落空导致取证轮失败）；`ci/gui-probe.py` 四主题取证。
  - 证据：`artifacts/gui-run-2026-10-24/`（四主题截图、`t` 四步循环色值比对、
    资源采样、真灰占比）。

- 性能测量战役（2026-10-24）：**T115 按冻结预算完成热点测量与优化**（ADR-025、NFR-201—210）。
  - 测量：`tests/stability/test_nfr_budget.rs`（NFR-207/209 常规回归；NFR-203/206 为
    `#[ignore]` 测量夹具）+ `script/measure_nfr_budgets.py`（真实产品进程采样，
    纪律字段齐备）→ `artifacts/nfr-budget-report.json`。七项候选预算全部实测达标：
    NFR-201 空载 RSS 23.12 MB、NFR-202 活跃 27.33 MB、NFR-203 切换增量 0.32 MB、
    NFR-205 TUI 空闲 CPU 0.0%、NFR-206 限速流式 0.682%、NFR-207 切换 p95 12.9 ms、
    NFR-209 单页 p95 19.8 ms（数值与样本数见 ADR-025 冻结表）。
  - 优化：NFR-209 同夹具实测 p95 40.8 ms 超标（预算 30 ms）——EXPLAIN 热点定位为
    DuckDB 多列 top-k 的 SEQ_SCAN（ART 索引不参与）；`events_page` 改为两阶段
    （仅 seq 窄列 top-k + seq 范围整行回取），同夹具 p95 40.8 → 19.8 ms，逐行语义
    一致（104 项 store 测试与翻页契约回归通过）。未修订预算。
  - 测量方法缺陷修正留档：NFR-205 需 FreeConsole/AttachConsole 到子控制台注入按键；
    NFR-206 须采样测试可执行文件本身而非 `cargo test` 包装进程（否则采到 0.0%
    歧义信号）。

- 功能缺口清偿批次（2026-10-24）：**八项功能缺口一次性落地**（T110—T112、T114、T156/G-01、
  Check 179/199/209、导出缺陷），全部有自动化测试与实测证据。
  - 受限 JS 引擎（T110，ADR-029 修订 ADR-024 的 D-08 条款）：Boa 0.21.1 经
    `runtime-js` feature 接入，默认构建零依赖零开销（`cargo tree` 无 boa）；
    Node API 六名字显式“能力不足”拒绝桩；固定 ECMAScript 测试集 9 例；
    基准：release 28 579.9 次/秒求值、测试进程 RSS 15.1 MiB、feature 二进制 +11.7 MiB
    （默认构建零增量）、许可证 Unlicense OR MIT。
  - Python worker（T111）：stdin 单行 JSON 协议（请求 ≤4 MiB、输出 8 KiB 有界缓冲），
    `PythonEnv` 记录解释器绝对路径/版本/实现名/ABI/C 扩展探测；受限档位五项不支持项，
    文档写明“承诺边界不是沙箱”。
  - GitBash payload（T112）：`verify_payload` 四重校验复用；五类能力探测（管道/重定向/
    含空格路径/超时终止/目标命令）本机 bash 5.3.9 真实取证；V-304 集成用例补齐（T114）。
  - 检查点事务语义（T156，撤销缺口登记 G-01）：增量差分写入（delta ≤64 KiB、保留有界）、
    任务状态+事件+检查点同事务提交（失败三表全回滚）、按引用恢复加载元数据/产物/游标；
    新增 `Check 256—258`。
  - TUI Diff 视图（Check 179）：接 `converge_differences`，按任务状态诚实映射验收判定，
    GUI 共用同一 ViewSource。
  - WS 事件广播（Check 199/209）：有界队列 64 帧/客户端 + 单线程非阻塞多路复用（生产路径
    零新增线程）；慢客户端断开不停别人（正常客户端最大帧间隔 199—209 ms ≈ 一个轮询周期）；
    >1 MiB 帧拒绝只断发送者（close 1009）。
  - 导出缺陷修复（Check 124 登记）：`events export` 对不存在的会话返回 `not_found`
    （退出码 60 + 可操作指引），不再与“存在但无事件”混淆。
  - CLI：`db checkpoint [--threshold|--autocheckpoint]` 与 `db restore --from --yes`
    接线（应用层判权、空库保护、审计沿用既有机制）；灾备指南 §8 同步改写。

- 内置字体批次（2026-10-23）：**四类 OFL 字体本地化与 GUI 分段渲染**（T153／T154，ADR-028）。
  - 资产：Inter（英语比例）、Noto Sans CJK SC（简中比例）、JetBrains Mono（英语等宽）、
    Sarasa Mono SC（简中等宽）四份**完整字体**与许可原文入库 `assets/fonts/`，
    `SOURCES.md` 记录上游、版本与 SHA-256；全部 SIL OFL 1.1，可再分发。
  - 子集：新增 `ci/subset-fonts.py`，字符集为 ASCII/Latin + GB2312 + 仓库文本字符，
    四份子集合计 7.68 MiB（完整文件不嵌入可执行文件）。
  - GUI：加载四份子集并按字符显式分段——比例文本拉丁 Inter／CJK Noto Sans CJK SC，
    等宽文本（diff 预览）拉丁 JetBrains Mono／CJK Sarasa Mono SC；不依赖字体回退顺序。
    空闲 RSS 41.1→71.8 MB、私有 17.3→40.3 MB，线程 24、句柄 243、CPU 0.00%，
    仍在 FR-712 预算内（余量约 24 MB）。
  - 未完成：TUI 字体安装/状态命令（T155／FR-717）；终端字体不可由程序强制，
    该命令只做用户级安装与终端配置提示。

- TUI 字体声明批次（2026-10-24）：**`whcode font install|status|uninstall`**（T155，
  ADR-028 修订 1、FR-717）。
  - `install` 把四份完整字体复制到用户字体目录（`%LOCALAPPDATA%\Microsoft\Windows\Fonts`）
    并写 HKCU 注册（`reg.exe` 子进程，零 unsafe、零新依赖）；来源支持 `--from` 显式目录、
    可执行文件旁与当前目录三级探测；`--dry-run` 预览；发布包不带完整字体，缺失时报
    可操作错误（指引 `--from` 与 `SOURCES.md`）。
  - `status` 检测安装状态（文件 + 注册）并**只读**解析 Windows Terminal settings.json
    的 `font.face`；`uninstall` 注销并删除，完全可逆，不触碰用户原有字体条目。
  - 终端字体不可由程序强制：`install` 只输出配置片段供用户自行粘贴，不改写用户配置。
  - 真机实测（`artifacts/font-run-2026-10-24/`）：装前全缺 → 装后四份 complete →
    `reg query` 独立交叉验证 → 卸载恢复原状；实测抓出并修复 WT 包族名笔误
    （`8wekybeld3zzbb` → `8wekyb3d8bbwe`，修复前 status 永远检测不到已安装的 WT）。
  - 分层：编排与报告在 `whcode-app::fonts`（注册表经 `FontRegistry` trait 注入，零平台
    分支），reg.exe 实现与路径探测在 `whcode-platform::fonts`，装配在 `whcode-bin`
    （`PlatformFontRegistry`）；i18n 词条 `cui.font.*` 中英齐备。

- GUI 达标批次（2026-10-23）：**字体、主题切换与最小化停绘**（T152）。
  - 字体：CJK 由“读入 19.7 MB `msyh.ttc`”改为**按族名使用系统字体**
    （`Font::with_name("Microsoft YaHei")`，候选 `SimHei`）。系统字体不可再分发，
    因此不随包发布子集；进程只探测文件存在性，不把字体字节读进内存。
    空闲 RSS 95.7→41.1 MB、私有内存 72.4→17.3 MB、句柄 234→244（仍 ≤ 256）。
  - 主题：新增 `t` 键循环三套主题（不重启，FR-713）；滚动条轨道改背景色、滑块改前景色，
    去掉主题外的 `#BEBEBE` 中间灰（灰阶占比 4.6%→1.4%）；`scrollable` 显式 `Fill`，
    修复长列表把页脚挤出可视区。
  - FR-714：最小化 10 s 的 CPU 增量为 0.000 s，还原后标题与画面一致；证据由
    `ci/gui-probe.py` 落 `artifacts/gui-run-2026-10-23/`（含 `theme_cycle` 逐帧色值比对）。
  - 证据脚本修正：声明 per-monitor v2 DPI 感知（物理像素口径）、按屏幕调整窗口并记录
    `dpi_scale`、`AttachThreadInput` 切前台后再注入按键、资源采样移到按键注入之前。
  - 发布包：`whcode.exe` 3.71→7.66 MB、zip 14.65→16.28 MB（iced + tiny-skia 依赖）；
    `ci/package-windows.py --verify` 三条命令通过，记录已刷新。
  - 未取得：125%/150% 缩放与 RTL 证据；应用初始窗口尚未适配工作区（探针代调尺寸）；
    恢复去抖未做帧级计时。详见 `docs/adr/ADR-027-native-gui-framework.md` 修订记录与
    `artifacts/progress-review-2026-10-23.md` §18。

- 交付批次（2026-10-23）：**CI 接线 + 发布包安装验证 + 三份指南 + quickstart 全流程留证**。
  - CI：五份 workflow 从 `ci/platform-matrix/` 迁入 `.github/workflows/platform-*.yml`
    （GitHub 只执行该目录，原位置等于从未运行）；Windows 流水线补齐计数、三方追溯、
    前端预算与打包安装四个门禁步骤。平台执行记录仍未取得（无远程/runner），
    Check 3／249 维持未通过。
  - 发布包：新增 `ci/package-windows.py`（白名单打包、仓库外解包运行验证），
    证据 `artifacts/install-verify-windows-amd64.txt`（Check 118 通过）。
  - 指南：新增 `docs/guides/tui.md`、`web-deployment-security.md`、`disaster-recovery.md`
    （逐条标注实现位置与未实现项），Check 119 通过。
  - quickstart：`artifacts/quickstart-run-2026-10-23.md` 记录 30 条目（成功 20、预期失败 5、
    未取得 5、缺陷登记 1、异常 0）；同步修正 `quickstart.md` 的命令面（`--session` 必填、
    `db compact`／`db archive` 的真实形态、`db purge --before` 为 Unix 毫秒）。
    交互式 TUI、真实 SSH 节点、72 h 长跑仍无证据，Check 124 维持未通过。
  - 新登记缺陷：`whcode events export --session <不存在>` 返回 `count=0` 且退出码 0，
    与“存在但无事件”不可区分（错误的空），待修。

- TUI 渲染修复与 V-003 取证（2026-10-23）：**歧义宽度字符缺字**。
  - 缺陷：页脚“按键 0”显示成“键 0”、“视图”显示成“图”，标题“会话”显示成“话”。
    根因是 `CrosstermBackend` 逐格绝对定位按 `unicode-width`（歧义字符 1 格）计算列号，
    而本机控制台把 `·`、`×`、`—`、`“”` 等渲染为 2 格，后一格写入覆盖尾格、整字被擦除。
  - 修复：新增 `crates/whcode-tui/src/rowbackend.rs`，改用**整行连续输出**（每行一次
    绝对定位），并按**运行时实测**的字形前进格数排版（制表符实测 1 格，与 Unicode EAW
    不一致，故不使用静态宽度表）；溢出行保留最右格锚定到最后一列，避免折行污染下一行。
  - 证据：`artifacts/tui-v003-2026-10-23/`（修复前后帧、像素截图、逐字宽度实测、
    resize API 实测、`summary.json` 10 项自动检查全部通过）。Check 24 补充复核，
    `docs/guides/tui.md` 新增 §7 记录根因、实测数据、代价与残留。

- 程序中文名由“旺皇 Code”改为**旺皇大模型执行框架**（2026-10-23，用户指定）：
  同步 `app.title`、`tui.title`、CLI `about`、Web 首页标题、TUI 视图断言与 README 标题；
  英文标识 `whcode`／`WHCode` 不变，历史变更记录不改写。
- GUI 立项（2026-10-23）：新增 FR-711—FR-715（原生桌面 GUI，只读 v1）与
  `docs/adr/ADR-027-native-gui-framework.md`（选型 iced + `tiny-skia` 软件光栅，
  默认不创建 GPU 上下文）。选型依据为五条路线的同口径实测：TUI 27.4 MB／4 线程、
  Win32 53.6 MB／8 线程（需 19 处 `unsafe`）、iced+软件光栅 80.9 MB／22 线程、
  iced+wgpu 206.5 MB、egui 350.8 MB（后两者必须 GPU）；证据
  `artifacts/gui-spike-2026-10-23.md` 与四张截图。新增 Task T149—T152、Check 250—252
  （250 通过，251／252 未通过：实现为零代码）；`whcode-gui` crate 尚未创建。
- GUI 骨架落地（2026-10-23，T150／T151）：新增 `crates/whcode-gui`（iced + `tiny-skia`，
  默认不建 GPU 上下文）与 `whcode gui` 入口；只读视图模型下沉为 `whcode_app::view_source`，
  由 TUI 与 GUI 共用（前端之间互不依赖）。新增 `ci/gui-probe.py`：三套主题截图、`3` 切视图、
  `q` 退出码与空闲 10 s 资源采样，证据 `artifacts/gui-run-2026-10-23/`。实测 RSS 95.7 MB、
  私有 72.4 MB、线程 24、句柄 234、空闲 CPU 0.00%，中间灰 1.34%—1.61%。
  Check 251 转入通过；Check 252 维持未通过（CJK 字体仍整份常驻、RSS 余量仅 0.3 MB）。
- 决策（2026-10-23）：**ADR-026 记录 GUI 铁律——桌面界面必须原生，严禁浏览器套壳**。
  禁止 WebView／WebView2、CEF、Tauri／wry、Electron、NW.js 以及“自绘窗口 + 内嵌 Web UI”
  等价形态；`whcode-web` 仅作独立浏览器前端（FR-603）。`AGENTS.md` §1 硬边界／§6 UI 纪律／
  §8 禁止事项、`decisions.md`（新增 D-15）、`compatibility.md` 已知限制同步登记；
  不新增 FR 与检查点，`checklist.md` 计数不变（GUI 尚无需求条目，落地前须先立需求与 ADR）。
- 里程碑批次（2026-10-23，Check 55／93／101／102／104／127／133／136／183 通过）：
  - **ADR-024（M8 运行时范围定性）**：JS 不交付引擎（`JsProvider` 声明 `Restricted`，
    执行返回结构化 `runtime_unavailable`，不得表述为 Node.js 支持）；Python 走子进程
    worker（记录解释器绝对路径/版本/实现名/ABI/依赖与 C 扩展探测）；Git Bash 为独立
    payload（来源白名单 + 版本 + 哈希 + 平台四重校验、五类命令验证）；不引入
    Boa／RustPython。同时记录 `whcode-bin → whcode-runtime` 装配依赖的边界（只读声明与
    探针，不加载动态库）。
  - **ADR-025（性能预算冻结）**：在 Windows 11 amd64 冻结 NFR-201—210，冻结值沿用
     spec 候选值；NFR-208（概览 p95 6 071 µs ≤ 50 ms）与 NFR-210（写入 6 921 条/秒
     ≥ 2 000 条/秒）达标，其余八项保持候选并登记责任人与退出条件；BSD 无证据不参与；
    `platform-matrix.md`／`decisions.md`（D-06/D-08/D-09/D-11）与 ADR-005/010/012
    未决项台账同步。
  - **payload 四重校验**（Check 102）：`PayloadMeta` 校验顺序固定为
    来源 → 平台 → 版本非空 → 哈希；新增 `SourceAllowlist`（精确匹配、去空白去重、
    空白名单拒绝一切），来源不明返回 `permission_denied`（不可重试）。
  - **能力等级可见性**（Check 101）：新增 `whcode-bin::runtimes` 清单，经 `doctor --json`、
    `doctor` 人类输出、TUI 摘要与 Web `GET /api/runtimes` 四处展示三档等级；界面路径
    不启动子进程。
  - **子进程取消与并发上限**（Check 104）：`worker::execute_with_cancel` 以 `AtomicBool`
    协作取消（轮询 ≤10 ms，`cancelled` 与超时区分）；`ConcurrencyGate`
    （`Mutex`+`Condvar`，`GatePermit` RAII 归还，不新建线程）限制同时在跑的子进程数，
    默认 `min(4, 可用并行度)`。
  - **Web 写命令落地**（Check 93／183）：新增 `POST /api/sessions/{new,rename,archive,delete}`、
    `POST /api/tasks/{retry,abort}`、`POST /api/purge`；破坏性命令默认只预览
    （`confirm=false`），显式 `confirm=true` 才执行——与 CUI `--dry-run`/`--yes` 同语义。
    数据形状统一到 `whcode-app::views`（`session_value`/`task_value`/`purge_counts_value`），
    三端共用同一字段集合；清理计数补齐 `messages`/`context_windows`/`session_overview`
    三个此前漏报的表名。新增应用层入口 `whcode-app::maintenance`（`purge_preview`/
    `purge_execute`，权限映射 `session.delete`），CUI 与 Web 共用。
    前端新增“维护”页签、会话新建/重命名/归档/删除预览与确认、任务重试/中止按钮、
    清理预览与确认、运行时清单（`data-i18n-placeholder` 支持新增）；体积仍在预算内
    （JS gzip 6 769 B / CSS gzip 946 B）。
  - **三方追溯门禁**（Check 127）：新增 `ci/traceability.py`（FR→任务、FR→验收、幻影 FR、
    幻影任务、编号连续唯一、缺口登记合规六条判据；支持 `FR-201—210` 区间与
    `FR-502/503` 并列写法），并新增“追溯缺口登记”节承载 FR-402/403/404（检查点增量差分、
    同事务提交、恢复加载引用）——登记须含责任人与退出条件，恢复覆盖后自动判为“登记失效”。
  - **资源测量信号修复**（`script/measure_resources.py`）：旧实现每次采样都启动
    PowerShell 枚举进程，29 s 的测试只采到 1 个样本并在“零样本”时输出“峰值 0 MB / PASS”
    ——把“没有信号”当成“达标”。改为持有进程句柄、用 Win32 `GetProcessMemoryInfo`／
    `GetProcessTimes` 50 ms 轮询，报告 `measured` 字段；零样本判为未取得信号并计入违规。
    本轮实测 `session_switch` 峰值 RSS 77.5 MB、491 样本。
  - **测试口径同步**：概览性能测试更名为 `overview_p95_within_frozen_budget_and_report_is_archived`
     并对比冻结预算（报告 `budget.frozen=true`）；`bench` 说明与 TUI 帧预算注记同步澄清
     “帧预算不属于 NFR-201—210、不随 ADR-025 冻结”。
- 稳定性与驻留修复（2026-10-23，Check 206／221 通过）：
  - **会话驻留缓冲**：`whcode-app::residency` 新增有界事件缓冲（200 条 / 256 KiB 双上限，
    超限返回 `backpressure` 而非静默丢弃）、`accounted_bytes` 占用统计与 `event_cursor`；
    卸载立即释放缓冲（只留元数据 + 游标），唤醒从空缓冲开始，历史由补拉还原；
    已卸载会话再收事件显式报 `invalid_state`。
  - **内存可观测性**：`whcode-platform::resources` 新增 `process_rss_bytes` /
    `current_rss_bytes`（Windows 经 `tasklist` 读工作集；其他平台返回结构化“延后”错误，
    不返回 0 伪装成功）。
  - **稳定性故障情形**：新增 `tests/stability/test_failure_modes.rs`（LLM 失败、断网、
    只读库写入失败、磁盘不足）与 `tests/stability/test_residency_memory.rs`
    （实测 RSS 37 756 928 → 6 275 072 字节，下降 31.48 MiB）。
  - **满盘错误分类**：`WhError::io` 将 `ErrorKind::StorageFull` 与 Windows `ERROR_DISK_FULL`
    （112）统一标注为“磁盘空间不足 / 清理空间后可重试”，其余 I/O 错误保留原文。
  - **测试隔离修复**：`whcode-store` 的临时库路径原为“PID + tag”，崩溃残留遇 PID 复用
    会读到旧库造成假失败（本轮全量跑暴露 3 例）；改为 `test_util` 进程内单例根目录
    （PID + 纳秒戳），同一 `tag` 仍映射同一路径。
- 收敛表优先项修复（2026-10-23，Check 144／171／224 通过、201 Windows 侧通过）：
  - **凭据隔离**：`whcode-runtime` 新增 `strip_credentials`（父进程继承与调用方显式设置的
    凭据型环境变量一并剥离：`KEY`/`TOKEN`/`SECRET`/`PASSWORD`/`CREDENTIAL`/`COOKIE`/
    `SIGNATURE`、`SSH_AUTH_SOCK`、`GPG_AGENT_INFO`、`WHCODE_*`），`worker::execute` 与
    provider 探测统一在启动前调用；用子进程探针 + 阳性对照证明“未剥离可见 / 剥离不可见”。
  - **检查点触发策略**：`whcode-domain::checkpoint::CheckpointPolicy`（定时 300 s、按步骤
    关闭、危险操作前开启、保留 10，三类阈值与保留数可配、越界即拒）经 `Config.checkpoint`
    加载期校验；`whcode-runtime::checkpoint` 重导出，避免新增依赖边。调度器接线仍属 M8
    装配，已在模块文档显式标注未接线。
  - **gettext PO 接口**：`whcode-domain::i18n` 新增 `parse_po`（续行、转义、`msgctxt`，
    跳过 fuzzy／复数／废弃条目）与 `I18n::load_with_po`（运行时 `<root>/i18n/po/<locale>.po`，
    256 KiB 上限、语言标识白名单禁路径穿越、缺失即回退内建）；`whcode-bin::load_texts`
    接线（`WHCODE_I18N_DIR` → 可执行文件目录；加载失败告警回退，不静默）。
  - **零残留进程（Windows）**：`whcode-platform` 新增 `process_exists`／`child_pids`，
    新增 `tests/stability/test_process_cleanup.rs` 启动真实 `cmd → ping` 进程树并断言父与子
    PID 在 `terminate_tree` 后均消失；BSD 进程组仍按 ADR-013 延后，Check 201 维持未勾选。
- 副作用恢复协议与三时点崩溃注入（2026-10-23，T114 部分交付／FR-410）：
  `whcode-store::tool_exec` 落地“意图—执行—登记”原语（`record_intent`/`mark_running`/
  `record_result`，状态迁移受限）与启动期恢复 `recover_uncertain`（prepared/running →
  `unknown`，单事务、`LIMIT MAX_RECOVERED + 1` 判截断、可重复执行）；
  `open_workspace_db` 在迁移后调用恢复并对非空结果告警（数量 + 前 5 个 ID + 下一步动作）。
  新增 `tests/crash/test_side_effect_recovery.rs`：父测试以 `--exact --ignored` 自启子进程，
  在步骤边界、意图后、执行中（副作用已落盘）、登记后四个注入点 `abort()`，父进程重开库断言
  恢复状态；“副作用已发生、结果未登记”用例以标记文件行数恒为 1 证实**不重放**。
- 门禁与平台层修复（2026-10-23，进度复核处置）：`whcode-platform` 新增 `sleep_command`
  （Windows `ping` / POSIX `sleep`，秒级粒度），`whcode-runtime` 的超时用例改经它构造命令，
  消除 `whcode-platform` 之外的平台分流残留；`tests/contract/test_layering.rs` 的平台判定
  marker 表补 `cfg!(windows`/`cfg!(unix` 宏形态（原表只覆盖属性写法，该类写法长期漏检）。
  构建脚本的平台条件编译同时改为按可用性探测外部时间命令（见下条）。
- 文档同步（2026-10-23）：README “当前状态”改为里程碑状态表 + 验收口径 + 门禁实测摘要，
  “核心能力”按 M1—M8 实际交付重写（并显式标注真实 LLM Provider 未接线、M7 服务端未交付）；
  ADR 清单更新至 023；`docs/matrices/compatibility.md` 已知限制第 4/5 条改写
  （M7 仅交付 SSH 客户端；实现完成不等于验收通过）；T121 注明风险台账落点为
  `docs/matrices/decisions.md`；进度复核报告 `artifacts/progress-review-2026-10-23.md`
  经 `.gitignore` 放行入库。
- 版本号改为**二进制构建时间**（2026-10-23，用户要求）：`crates/whcode-bin/build.rs` 在
  构建时取系统时钟注入 `WHCODE_BUILD_STAMP`（**本地时间** `YYYY-MM-DDTHH:MM±HH:MM`、
  精确到分钟）。时区获取**不做平台判定**（NFR-101：平台条件编译集中在 `whcode-platform`，
  构建脚本同样计入契约测试），改按可用性依次探测外部时间命令（`powershell` → `date`）；
  两者均不可用时回退 UTC `...Z` 并输出 `cargo:warning`（不静默降级）；零新依赖、零 unsafe。
  `whcode --version`、`doctor` 文本与 `doctor --json` 的 `whcode_version`
  均报告该时间戳。Cargo 包版本保持 `0.1.0`（语义化版本用于依赖与打包；展示版本 = 构建时间）。
- 程序中文名调整为“旺皇 Code”（2026-10-23）：中文文本层 `app.title`、TUI 中文标题、
  CUI `--help` 简介、Web 页首标题与 README 标题同步；英文名保持
  `WHCode Coding Harness` / `whcode` 不变（`?locale=en` 与 `LANG=en` 路径不受影响）。
- 批次 4：Web 仅限局域网 + 认证边界（2026-10-22，ADR-023）：`serve --web` 增加
  `--token-file`；地址边界只允许回环或 RFC1918 私网（公网/`0.0.0.0` 拒绝）；局域网
  监听强制认证与 Origin 检查；前端从 URL fragment 读取 token 并以 Bearer 调用 API；
  响应加 `cache-control: no-store`。Origin 语义修订：缺失 Origin 两种模式均放行
  （同源 GET 真实形态；跨站由 Bearer 阻断），带 Origin 必须命中允许集。
- 批次 3：文本层端到端接线（2026-10-22，T130）：zh-CN/en 词表扩至 55 键并新增
  `resolve_fmt`/`entries`；TUI 标题/页脚/空态与视图摘要、CUI 人类可读输出、Web 标签/
  状态/摘要统一经 `whcode-domain::i18n`；Web 新增 `GET /api/i18n`（?locale= →
  Accept-Language → zh-CN，返回 rtl 与词条）与前端 `data-i18n`/`<html lang dir>`；
  `?locale=` 显式覆盖。修复主入口路由回归（`whcode --workspace DIR` 误入 clap）与
  首屏任务列表延迟。数据字段/错误码/退出码不随语言变化。
- 批次 2：CUI 命令调度装配（2026-10-22，T084/T085 接线）：`whcode <command>` 经
  `whcode-app` 执行会话/任务/事件/状态/SDD 状态与 `db` 维护命令（stats/check/purge/
  compact/archive/explain），`--json` 统一信封、错误四字段、稳定退出码（新增用法错误
  `2`）；`--workspace`/`--json` 为全局旗标；未接线命令（run/events show/spec 门禁/
  runtime/db checkpoint）显式失败。新增写入并修复：显式删除不套 TTL 活跃窗口保护
  （避免“删除刚创建的会话”被静默跳过）。同命令一致性用例（CUI vs Web 读命令）落地。
- 批次 1：前端数据接入（2026-10-22）：TUI 新增 `StoreViewSource`（装配根实现）——六视图
  经 `whcode-app` 只读命令供给（会话/任务/事件/上下文/Spec 真实数据；`j`/`k` 选择会话、
  `r` 刷新、`> ` 选中标记；数据源错误显式写入摘要行，打开失败回退空数据源并告警）。
  Web 新增 `/api/tasks`（会话/工作区总览）与任务列表、会话条目点击选择（aria-current、
  URL 同步、键盘可达）、无参数时自动选中首个会话。修复会话切换的并发事件重复（在途
  守卫 + 会话快照校验 + 游标去重）与事件游标起点负数。演示夹具扩展 3 个任务。
- Web 服务装配与端到端测试（2026-10-22，T090—T095 补装配 + T135/T136 收口）：
  `whcode serve --web [--bind HOST:PORT] [--workspace DIR] [--config PATH]`
  （contracts/cui-cli.md §1）——静态前端**编译期嵌入**（固定白名单路由、无目录遍历面）
  + `/api/*` 经同一应用服务；顺序服务循环（DuckDB 连接 `Send` 非 `Sync`，ADR-002）；
  WebSocket 握手 + 正常关闭（会话推送未实现，前端不依赖）；外部绑定拒绝（FR-606 实测）。
  ADR-022 修订 Origin 匹配（scheme+host、端口不参与；回环模式缺失 Origin 放行，
  非回环 host 仍拒绝）。新增演示工作区夹具 `tests/integration/seed_web_demo.rs`（幂等）。
  真实浏览器与桌面取证：`artifacts/web-browser-2026-10-22.txt`、
  `artifacts/tui-computeruse-2026-10-22.txt`（截图 `web-browser-2026-10-22/history-view.png`）。
- T082/T083/T129/T135 TUI 接线 + T136 收口 + T128 配置接线（2026-10-22）：六视图接入
  真实运行循环（`1`—`6` 切换、`ViewSource` 准备层、`EmptyViewSource` 空数据源显式
  “暂无数据”不伪造）；脏标记门控与空闲零重绘进入循环，重放证据 `run_scripted_steps`
  与真实循环共用 `LoopCore`（探测计数/最小化跳过/还原单次重绘均断言）；窗口最小化
  探测接线（ADR-021 修订：仅待绘制帧 + 输入静默 ≥1s 时探测、间隔 5s→60s 指数退避、
  检测到最小化回落 5s——空闲零探测）；帧路径限行投影 `render_lines_limited`（帧成本
  由终端尺寸界定，帧预算归档 `artifacts/tui-frame-budget.json`，release p95 448 µs）；
  主题经 `ui.theme` + `WHCODE_UI_THEME` 选择并进入渲染单元（FR-612）；前端审计扩展
  `suspend.js` 与 NFR-212 断言（运行时路径禁 GPU 上下文探测、无 `requestAnimationFrame`）；
  真实控制台六视图取证 `artifacts/tui-views-2026-10-22.txt`。
- T068—T081 SDD 门禁状态机（M4）：`whcode-speckit` 交付版本化工作流配置与应用层
  状态机（FR-302）、Markdown 解析器（未解析段落/重复 ID/未识别字段报告 + 纠偏重试
  ≤2 次，仍失败 blocked 并保留原文，FR-303/309/R-06）、Constitution 创建/导入/变更
  审计（FR-301）、稳定 ID 与引用校验（FR-304）、双向追溯与断链检出（FR-305）、
  Analyze 五类缺陷检出（FR-306）、Converge 四态判定与差异报告（FR-310/311）。
  `whcode-app` 交付门禁强制执行（高优先级澄清阻止 Plan、Analyze 阻止 Implement，
  FR-307/308）与 force-advance（reason 必填 + 审计含 actor/reason/跳过门禁/产物版本/
  时间戳，FR-312）与阶段角色显式注入（FR-313）；快照 `session.stage` 对四端同源
  （FR-314）。store 迁移 v5（`sessions.stage` 可空列 + 回填，DuckDB ALTER 限制已记录）。
  speckit 21 例内联、app 5 例新增、CUI spec_cmd、集成测试 V-201—V-207 七项判定
  （`tests/fixtures/sdd/` 违规产物夹具，T081）。
- T056—T067、T132 应用服务（M3）：`whcode-llm` 交付 Provider 语义与桩实现（能力探测/
  取消/流式/计量来源/超时/错误归一化，FR-201）、双队列事件路由（关键不丢弃返回
  `backpressure`、展示可合并并留可查询标记，FR-206/ADR-006）、四级追踪与双层脱敏
  （字段名 + `sk-`/`Bearer` 值模式）与完整性标记（FR-203/208/D-05）、链路关联与断链
  检出（FR-204）、计量来源两级（估算标记 `cost_is_estimate`，FR-207）、传输层进度
  事件（FR-616）。`whcode-app` 交付上下文加载器契约（`items + next_cursor +
  consumed_budget + truncated_reason` 有界迭代，FR-105）、压缩摘要指针（压缩后原文
  仍可查，FR-107）、事件导出（脱敏策略随导出注明，FR-205）、按游标补拉（FR-202/605）。
  `whcode-cui` 交付预算视图（FR-108）与事件 JSON/JSONL 视图。18 例 llm 内联、
  7 例 app 新增、3 例 CUI、1 例集成测试（脱敏/串联/截断/补拉，V-103 关联）。
- T046—T052 应用服务（M2）：`whcode-app` 交付会话命令（new/list/show/rename/archive/
  delete，FR-101）、会话切换有界加载（元数据 + 预聚合概览 + 50 条尾部 + 事件游标，
  FR-102）、任务总览（阶段分布/完成度/阻塞/活跃，FR-103）、任务详情五类信息与
  retry/abort 状态机（FR-104/401/408）、能力模型权限检查（拒绝统一
  `permission_denied` 不可重试，FR-604）、四端同源状态快照（FR-314；`stage`/
  `context`/`llm`/`runtimes` 属 M3/M4/M8，显式 `None`/空标注）。删除复用清理全链
  （预览/确认/审计/活跃保护，FR-509）。28 例内联测试。
- ADR-018：`whcode-app` 经 `whcode-store` 公共 API 访问存储、SQL 只在 store；
  AGENTS/module-design 分层口径同步修订。store 新增 `directory`（会话目录，
  schema v4 会话 ID 序列）与 `tasks`（任务投影，状态/阶段分布、有界详情读取、
  产物只出引用）存储原语；purge 判据扩展按会话 ID 清理；迁移 v0→v4/v1→v4/
  v2→v4/v3→v4 路径补齐。
- T053—T055 集成测试（`tests/`）：`gen_dataset` 夹具（10 万事件 + 1 万任务固定
  分布）；`session_switch` 验证切换有界加载与双向游标无重复无遗漏（V-101/SC-001）；
  `overview_perf` 报告 1 万任务概览 p50/p95/p99 并归档
  `artifacts/overview-perf-m2.json`（p95 7.6 ms，候选预算 50 ms，预算未冻结——
  V-102/SC-002，D-06）。
- T045/T043/T044 集成测试（`tests/integration/`）：`space_report` 覆盖清理/压缩前后
  文件大小、WAL、已用块、可用块四项统计并显式排除任何“VACUUM 释放空间”承诺；
  `durability` 以子进程 `abort`（0xC0000409 fail-fast，不运行析构）模拟进程终止，
  重开后 WAL 重放还原全部已确认事务、`seq` 唯一、按幂等键重放返回既有 seq（V-104/V-106）；
  `idempotency` 覆盖跨写者重启去重、同键不同载荷确定性返回既有结果、缓冲中同键
  不得重复入队（V-106）。
- T042 WAL 策略：`wal.rs` 提供阈值设置（白名单校验后透传 `checkpoint_threshold`/
  `wal_autocheckpoint`，`None` 保持现状）、显式/空闲窗口 checkpoint 与纯函数空闲判定；
  高负载路径无强制 checkpoint，自动阈值行为经 `monitor::wal_status` 观测。
- T041 compact：`compact.rs` 实现 D-10 流程（进程内维护锁 → CHECKPOINT 停写 → 文件复制 →
  副本校验（schema 版本/必需索引/逐表行数）→ 原子切换（备份改名 + 失败恢复）→ 复验）；
  副本校验失败或切换失败不动原库（Check 41）；`SpaceReport` 记录文件大小/WAL/已用块/
  可用块四项；不承诺缩小文件（FR-510、R-09）。BSD 文件锁语义按 ADR-013 延后取证。
- T040 导出/导入：`export.rs` 实现 `whcode-export` v1（UTF-8 JSON：清单 + 表数据 +
  分块校验和）；导出 11 张业务表（`audit`/`runtime_state`/`schema_migrations` 不出库），
  流式写出无 `OFFSET`；导入前依次校验内容哈希、格式/版本、schema 兼容（导出版本 ≤
  目标版本）、分块校验和、列一致与主键/唯一键冲突，任一失败整体拒绝（Check 40）；
  导出写 `data_export` 审计，导入不在强制审计清单（决策已记录）；时间戳经 SQL CAST
  往返无损。
- T039 清理与归档：`purge.rs` 实现会话归档（全有或全无）、按时间清理与 TTL
  （`--before`/TTL 判据，支持仅清理已归档会话）；清理以会话为根删除 `tasks`、
  `checkpoints`、`runtime_executions`、`events`、`messages`、`stage_artifacts`、
  `context_windows`、`session_overview` 与 `sessions` 行，`audit`/全局行不清理；
  FR-509 四项机制：`preview_purge` 只读冻结清理集、`execute_purge` 强制显式确认、
  删除与 `db_purge` 审计同一事务、活跃会话保护（显式名单 + 默认 24h 活跃窗口，
  预览与执行两时点各检查一次，跳过集在结果与审计中报告，`Abort` 策略可整体拒绝）；
  10 例测试覆盖预览—执行一致、确认拒绝、TTL 边界与活跃窗口交互、空清理审计。
- T038 监控：`monitor::collect` 一次输出数据库统计、14 表精确行数、WAL 状态与写者队列深度；
  `plan_query` 仅接受只读查询，支持 `EXPLAIN`/`EXPLAIN ANALYZE`；写者服务新增
  `queued_len`/`capacity` 诊断指标（`AtomicUsize`，SeqCst）。
- T037 会话概览：`session_overview` 预聚合与事务化重建（单会话/全量），标注 `session_id`
  为强一致键、计数与阶段分布为最终一致；6 例测试覆盖滞后检测、upsert、空会话与未知会话拒绝。
- T036 索引与计划：schema v3 补齐 messages `(session_id, ts, id)` 与 tasks `(session_id, stage)`
  索引，删除被覆盖的旧消息索引；新增索引注册表与完整性检查；基准实验记录 8 条关键查询的
  `EXPLAIN`/`EXPLAIN ANALYZE`——单列索引命中，复合索引在 DuckDB 1.5.6 未触发扫描，顺序扫描
  已逐条论证（`artifacts/query-plan-report.json`）。
- T035 游标分页：`events` 按 `seq`、`messages` 按 `(ts, id)` 建立稳定全序，双向排他游标；
  单页上限 1000，无 `OFFSET` 路径；5 例测试覆盖重复请求一致与双向无重复无遗漏。
- T033 跨版本迁移：schema 升级到 v2（事件 `request_id`/`tool_call_id` 追溯索引，FR-204）；
  集成测试覆盖 v0→v2、v1→v2 数据保留与中断回滚（版本号不前移、半成品索引不残留）。
- T034 写者服务：专用写线程 + 有界通道 + 同步确认（ADR-017）；`whcode-store` 34 例测试通过，
  压力证据 `artifacts/writer-service-stress.json`（4 000 事件、`seq` 唯一连续、p50 45 µs）。
- 用户复核接受桌面自动化 TUI 记录，关闭 V-003 并勾选 Check 24；方向键/raw mode 残留限制已注明。
- V-003 桌面自动化冒烟：resize、Ctrl-C、q 均通过；非人工逐键，人工复核待确认（`artifacts/tui-manual-2026-10-21.txt`）。
- T032/T033：14 表 schema 与迁移集成测试；写者服务并发设计档案 ADR-017（T034 设计先行）。
- M0 按 ADR-016 有条件收口：Windows 工程基线 Go；V-003 人工项待补，V-004 延后 M7，V-006 预算不冻结；新增 TUI 人工冒烟协议。
- 工程准则应用至本项目：新增 `ci/check_counts.py` 计数门禁、证据层级/三次复查/可逆性规则与 `doctrine-application.md`；T148、Check 249。
- 新增 `engineering-doctrine/`：可移植工程哲学、过程、需求、设计、并发、安全、UI、交付与模板。
- 完整读取 `sacred_sources.duckdb` 的一刻哲学与四版前言，新增 `docs/guides/yike-philosophy.md`；NFR-220—222、T147、Check 246—248。
- 哲学增补自由、洞穴与安全：不定义用户自由、退出权、反全知幻觉、证明优先、主体性、安全反教条；NFR-218/219、T146、Check 244—245。
- 新增 `docs/guides/performance-and-concurrency.md` 与 ADR-015：并发设计先行、一手文献门槛、汇编例外；NFR-216/217、T145、Check 241—243。
- 新增 `docs/guides/philosophy.md` 与哲学门禁：形式主义审查、正负和解、三重时间依据、
  0 信任原则。
- 需求基线新增 NFR-211—215：资源占用（内存/GPU/线程/句柄）、GPU 纪律、安全优先、
  BSD 代码兼容与禁用 GNU 工具、内存安全与零 `unsafe`。
- 新增 `AGENTS.md` 代理协作入口与过程文档集（软件工程过程、需求工程、设计原则、模块设计、
  UI 设计、测试模型）。
- 契约测试新增 workspace lints 继承校验，确保全部成员保持 `unsafe_code = "forbid"`；
  clippy 增 `mem_forget = "deny"`。
- 新增 `docs/guides/test-model-sensenova.md`，记录图像输入实测与 `thinking` 对象形态。
- NFR-204 判定改为组合判据（2026-10-26，用户批准，ADR-025 修订记录）：冻结值 ≤ 0.5 MB/h
  不变；判定改为“前置条件（release、样本 ≥ 60、单 PID、`event_missing` 全程 0、线程/句柄
  恒定）+ 五要素 + 三态结论（通过／违反／无权判定）”，估计量结论冲突一律无权判定。
  长跑夹具补齐 ADR-025 包络（`memory_limit='192MB'`／`threads=min(4, 逻辑核数)`）与
  summary 纪律字段（`build_profile`、引擎版本、包络回读值、样本 `pid`）；新增
  `.github/scripts/analyze-nfr204.py` 在 `long-run.yml` 程序化判定，verdict 随 artifact
  归档并进公开注解。run 40154046118 维持“现行口径超预算、按组合判据无权判定”登记。
- CI action `cross-platform-actions/action` 升级至 v1.7.0 并固定 SHA（清单复核日期
  2026-10-26；周度联网复核发现的唯一漂移，其余六个 action 经认证途径复核无漂移）。

### 修复

- Web Origin 校验全串精确比较误伤真实浏览器（Origin 含端口；同源 GET 不带 Origin →
  一律 403）：按 ADR-022 改为 scheme + host 匹配（回环模式缺失 Origin 放行，
  非回环 host 仍拒绝；认证模式仍要求 Origin）。
- `serve --web` 静态路由未剥离查询串：`GET /?session=…` 落入 404——已修复并加回归断言。
- Web 挂起（blur/visibilitychange）期间未暂停轮询（FR-617）：真实浏览器实测挂起
  2.5 s 内仍发出 9 次 API 请求 → 修复后 0 次；恢复单次刷新后续拉，游标不重复不遗漏。
- `whcode-tui` 的 `theme` 模块此前**未在 `lib.rs` 声明**（文件在盘但未编译，测试从未
  运行）——已声明并接线（T128 收口，2026-10-22）。
- `tests/stability/run_stability.sh` 工作负载（`extreme_scale` 循环）在异常退出路径
  **不清理**：曾遗留负载循环 4 小时（干扰后续构建与测试）。修复：`EXIT`/`INT`/`TERM`
  trap + `taskkill /T` 进程树清理（Windows 无进程组语义，单杀子 shell 不终止 cargo 下游）。
- 入站 TLS 密文暂存跨 tick 被清空（2026-10-26，Check 284）：`read_tls` 只消费到记录边界时，
  余下密文被下一次读取覆盖，表现为 `cannot decrypt peer's message`。现保留未消费字节并
  按 `MAX_TLS_CIPHERTEXT` 显式限界，补 400 KiB 部分写续传、明文单次读取上限与 TLS 第 97 条
  连接直接关闭测试。
- BSD DuckDB 2.0 源码构建在 `cmake --install` 阶段因静态库体积/安装规则失败（run
  `40267545791`，`store_gate = NO-GO`）：改为只构建 `libduckdb.so` 并手工复制共享库与
  `duckdb.h`，不经 CMake 安装规则；NetBSD 的 rustup 安装改为仅在 `rustc` 可执行时前置 PATH，
  下载失败回退 pkgsrc 并显式 SKIP。
- 测量证据的环境字段不再伪造（2026-10-25）：`test_memory_limit`／`test_writer_stress`／
  `test_query_plan` 曾把 `machine_note` 写死为本机机型与内存，GitHub runner 上生成的证据
  同样带着该字符串。现改为如实标注“未采集”，保留实测的 `os`／`arch`／`logical_cores`；
  三个夹具已用 `--ignored --nocapture` 复跑并重新生成证据。CI 产物复测记录见
  `artifacts/ci-artifact-verify-2026-10-25.md`。

### 计划

- M1 存储与事件基座：14 表 schema 与可重复迁移、单写者服务线程、游标分页、预聚合概览、
  清理/压缩、监控（tasks.md T032—T045）。

## [0.1.0-m0] — 2026-10-21（M0 基线，预发布快照）

### 新增

- **存储**：DuckDB 单文件持久化（官方预编译动态库 1.5.6，SHA256 校验）；数据库冒烟四步
  （创建、事务写读、关闭重启、迁移幂等）；事件写者原型（幂等键、批次阈值、关键事件确认、
  错误传播与批次保留）。
- **写者性能**：批量落库（分块 IN 查询已存在键 + 分块多行 `VALUES` 参数化插入 + 插入前
  分配连续 `seq`，不再逐条回读）；实测吞吐中位数 **6 921 条/秒**（20 000 条 × 3 次，
  Windows 11 / i7-1260P / release / DuckDB 1.5.6 / `memory_limit=192MB`）。
- **TUI**：最小闭环（尺寸探测、事件循环、键盘与 resize、退出、终端恢复守卫）；
  非交互 stdin 时**不进入**事件循环（修复管道调用挂起的缺陷）。
- **SSH 客户端原型**：公钥认证、受限命令执行、超时与输出上限、按“意图—执行—登记”留痕。
- **CLI**：`--version`、`doctor [--config PATH] [--json] [--verbose]`、
  `bench baseline --out PATH [--events N] [--repeat R]`；`doctor --json` 增加
  `whcode_version` 与运行期 `duckdb_engine_version`。
- **工程体系**：十三 crate 分层与可执行契约测试（前端不触库、平台分支收敛、目录分类门禁）；
  五平台 CI 定义；依赖记录脚本；基线基准夹具与稳定性测试占位；LF/UTF-8 编码策略；
  SECURITY.md、CONTRIBUTING.md、PR/Issue 模板；BSD-2-Clause 许可（FreeBSD 中文社区）。

### 变更

- 平台范围收敛为 **Windows 11 amd64**（ADR-013），不考虑任何 32 位平台；
  FreeBSD/NetBSD/OpenBSD/DragonFly 延后，CI 改为手工触发。
- MSRV 与可复现工具链分离：`rust-version = "1.88"`（MSRV），`rust-toolchain.toml` 锁定
  `1.99.1`。
- 基准夹具 `memory_limit` 由未经验证的 384MB 改回 §5.4 基线 192MB（ADR-012 证伪了
  “192MB 会 OOM”的断言）。

### 修复

- 事件写入逐条回读 `seq` 造成的吞吐瓶颈（158 → 6 921 条/秒）。
- TUI 在“管道 stdin + 控制台 stdout”环境永久等待按键。
- 错误对象在无细节时省略 `details` 键，违反契约四字段要求。
- 有界队列在快照溢出时可能淘汰关键条目，违反“关键事件不得静默丢弃”。

### 已知限制

- 性能预算**未冻结**：缺 72 小时时间序列（NFR-204、§11.5）。
- V-003 交互四项（物理键盘、resize 重绘、Ctrl-C 恢复、强杀后 raw mode）待人工留证。
- SSH 服务端与运行时（JS/Python/Shell）尚未实现（M7/M8）。
- Web UI、CUI 命令树、SDD 门禁状态机尚未实现（M2—M6）。

## [0.0.0] — 2026-10-20

### 新增

- 初始工程骨架：Cargo workspace（13 crate）、领域类型、有界队列、配置与日志脱敏、
  分层与平台隔离契约测试。
