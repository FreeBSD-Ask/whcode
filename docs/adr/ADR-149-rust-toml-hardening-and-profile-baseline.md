# ADR-149：Rust TOML 配置加固、lint 基线与构建 profile 修订

- **状态**：已批准（2027-01-01，用户对逐项询问后的配置方案回复“全部批准建议”）
- **关联**：`Cargo.toml`、`.cargo/config.toml`、`rust-toolchain.toml`、`rustfmt.toml`、`clippy.toml`、`deny.toml`、`.cargo/audit.toml`；ADR-069、ADR-073、ADR-109、ADR-141、ADR-148；NFR-215、NFR-226；AGENTS §4.1
- **上游依据**：Cargo Book《Configuration》《Profiles》《Manifest》《Lints》（Rust 1.101）；
  rustc 1.101 codegen options 与 lint listing；Clippy 1.101 configuration 与 lint 清单；
  rustfmt 1.12 configuration；cargo-deny 0.22 checks 配置参考；cargo-audit 0.23 `audit.toml`
  示例；本机 `rustc 1.101.0 (4fe83d837 2026-12-22)` 与 llvm-mingw 20261215 实测
- **适用标准**：ISO/IEC 25010:2023（安全性、可维护性）；RustSec Advisory Database；
  SPDX 3.0.1（标准基线 `docs/guides/standards-baseline.md` 登记的现行版本，2026-12-03 用户
  指令采用；许可表达以 SPDX 表达式承载，版本无关）；Cargo 官方配置参考
- **责任人**：构建与工具链负责人、安全（供应链）负责人、各 crate 维护者

## 1. 背景与真实矛盾

2026-12-31 的配置现状只覆盖了部分质量面：`unsafe_code = "forbid"`、`mem_forget = "deny"`、
`unused_dependencies = "warn"`、dev `line-tables-only`、release `strip = "symbols"`，CI 已运行
`fmt`、`clippy -D warnings`、`RUSTDOCFLAGS=-D warnings cargo doc`、`cargo deny check` 与
`cargo audit --deny yanked`。仍存在以下真实矛盾：

1. **二进制缺少确定性加固**：gnullvm 目标的 `-C control-flow-guard=yes` 单独使用只产生
   `CF_INSTRUMENTED` 标志，实测 `GuardCFFunctionTable = 0`，不构成控制流保护；C 依赖未开启
   栈保护；release 未开启整数溢出检查，也未净化嵌入的构建机路径。
2. **lint 存在空档**：`unwrap`、占位符、抑制理由、API 文档、公开项可见性、`Debug` 实现、
   `let _ =` 丢弃 Drop 值、rustdoc 反引号等没有进入 manifest 级门禁；本地构建与 CI 的
   `-D warnings` 不一致。
3. **构建 profile 未按当前目标重新评估**：ADR-109 当时以“构建时间成本未测量”为由不加
   LTO 与 `codegen-units = 1`；发布符号由 CI 归档的口径没有对应的 profile 与产物。
4. **供应链检查仍偏宽**：构建脚本可自由存在、未扫描可执行文件与解释型脚本；许可证未覆盖
   dev-dependencies、未拒绝未使用的许可白名单项；advisory 忽略项缺少过期与补丁可用性治理。
5. **取包与解析层缺少纵深**：未设置发布冷却期、TLS 最低版本、吊销检查与 MSRV 解析回退。

## 2. 决策（逐项对应用户确认结果）

### 2.1 安全加固（`.cargo/config.toml`、`Cargo.toml`）

1. **Windows CFG**：在 `[target.x86_64-pc-windows-gnullvm]` 与
   `[target.aarch64-pc-windows-gnullvm]` 的 `rustflags` 中加入
   `-C control-flow-guard=yes` 与 `-C link-arg=-Wl,/guard:cf`。链接参数为函数表所必需：
   `x86_64` 探针在只加前者时 `GuardCFFunctionTable` 为 0，两者同加后函数表 592 项且可运行；
   ARM64 的链接器参数接受、代码生成与原生运行均已由 `windows-11-arm` CI 回填（见 §10）。
2. **帧指针**：上述两个目标同时加 `-C force-frame-pointers=yes`，改善回溯与采样；rustflags
   不区分 profile，dev 与 release 同时生效。
3. **C 依赖栈保护**：在 `[env]` 为两个 gnullvm 目标设置 `CFLAGS_*` 与 `CXXFLAGS_*`
   （`CFLAGS_x86_64_pc_windows_gnullvm`、`CFLAGS_aarch64_pc_windows_gnullvm` 及对应
   `CXXFLAGS_*`），值为 `-fstack-protector-strong`。Rust 1.101 stable 的 `rustc -C help` 无
   `stack-protector`，实测报 `unknown codegen option`，故只在 C 依赖侧实施；DuckDB 预编译载荷
   不受影响；采纳后须全量构建与测试验证。
4. **panic 策略**：release 保持 `panic = "unwind"`。不采纳 `abort`：`TerminalGuard` 依赖
   Drop 在 panic 展开时恢复终端（`guard_restores_when_body_panics` 测试），abort 会跳过 Drop。
5. **release 整数溢出检查**：`overflow-checks = true`，使 release 与 dev/test 行为一致，
   避免静默回绕。
6. **路径净化**：`trim-paths = "object"`，去除可执行文件与库中嵌入的本机构建路径；不采用
   `all`，避免重映射编译器诊断路径影响本地工具消费。
7. **取包与解析**：`[registry] global-min-publish-age = "7 days"`；
   `[http] ssl-version = "tlsv1.2"`、`check-revoke = true`；
   `[resolver] incompatible-rust-versions = "fallback"`。

### 2.2 编译优化与 profile（`Cargo.toml`）

8. **release**：`lto = "thin"`、`codegen-units = 1`、`strip = "symbols"`、`panic = "unwind"`；
   显式写出 `opt-level = 3`、`incremental = false`、`rpath = false`、
   `debug-assertions = false`、`overflow-checks = true`、`trim-paths = "object"`。
   不采用 fat LTO 与 release `debug-assertions = true`。
9. **发布符号**：新增 `[profile.release-symbols]`，`inherits = "release"`、`debug = 2`、
   `strip = "none"`，供 CI 构建并归档符号，不随发布包分发。
10. **dev/test**：`[profile.dev] debug = "line-tables-only"` 保留；不设置
    `[profile.dev.package."*"] opt-level = 1`，保持编译速度与 `target/` 体积预算。

### 2.3 Lint 基线（`Cargo.toml`、`clippy.toml`、`rustfmt.toml`）

11. **Rust lints**：保留 `unsafe_code = "forbid"`；新增 `warnings`、
    `unsafe_op_in_unsafe_fn`、`missing_unsafe_on_extern`、`unsafe_attr_outside_unsafe`、
    `non_ascii_idents`、`keyword_idents_2024`、`unexpected_cfgs`、`let_underscore_drop`、
    `missing_docs`、`unreachable_pub`、`missing_debug_implementations` 均为 `deny`。
12. **Clippy lints**：保留 `mem_forget = "deny"`；`dbg_macro`、`todo`、`unimplemented`、
    `allow_attributes_without_reason` 由 `warn` 升 `deny`；新增 `unwrap_used = "deny"`、
    `undocumented_unsafe_blocks = "deny"`、`multiple_unsafe_ops_per_block = "deny"`；
    不引入 `clippy::pedantic` 全组。
13. **`clippy.toml`**：根目录新建，`allow-unwrap-in-tests = true`；同步更新
    `tests/contract/test_layout.rs` 的允许文件清单与 `docs/guides/repository-layout.md`。
14. **rustdoc lints**：`[workspace.lints.rustdoc]` 显式将
    `broken_intra_doc_links`、`private_intra_doc_links`、`bare_urls`、`invalid_html_tags`、
    `invalid_rust_codeblocks`、`invalid_codeblock_attributes`、`invalid_markdown_table`、
    `redundant_explicit_links`、`missing_crate_level_docs`、`unescaped_backticks` 设为
    `deny`；其中 `missing_crate_level_docs` 只属于 rustdoc 工具表。
15. **Cargo lints**：`unused_dependencies`、`unused_workspace_dependencies`、
    `missing_lints_inheritance`、`unknown_lints` 均为 `deny`。
16. **rustfmt**：保持 stable 1.101 单一工具链；不启用 `format_code_in_doc_comments` 等
    nightly-only 项；`rustfmt.toml` 显式写入 `style_edition = "2024"`，其余稳定项保持现行取向。
    不写入 `unstable_features = false`：stable rustfmt 1.12 对显式设置该键输出
    “unstable features are only available in nightly channel”警告（实测），而默认值即 false，
    故以不写入维持禁用；该偏离记入 §8。

### 2.4 供应链与审计（`deny.toml`、`.cargo/audit.toml`）

17. **构建期扫描**：启用 `[bans.build]`，设置 `allow-build-scripts` 白名单（仅列出的 crate
    允许带构建脚本）、`executables = "deny"`、`interpreted = "deny"`、
    `enable-builtin-globs = true`、`include-dependencies = true`、`include-workspace = true`、
    `include-archives = true`；需要放行的预编译归档以带 SHA-256 的 `[[bans.build.bypass]]`
    登记。
18. **多版本**：`[bans] multiple-versions = "warn"`（由 `allow` 升级）；`wildcards = "deny"` 与
    `allow-wildcard-paths = true` 保留。
19. **许可证**：`[licenses]` 设 `include-dev = true`、`unused-allowed-license = "deny"`、
    `unused-license-exception = "deny"`、`confidence-threshold = 0.95`；按实跑结果校准
    `allow` 列表与 `self_cell`／`r-efi` 例外，不得无理由加入新许可。
20. **Advisory 治理**：`unmaintained` 与 `unsound` 保持 `workspace` 级别；
    新增 `unused-ignored-advisory = "deny"`、`ignore-expiry = "P90D"`、`patched = "deny"`；
    `ignore` 保持空列表。不升 `all`，ADR-148 的依赖替代评估继续生效。
21. **源约束**：`[sources] required-git-spec = "rev"`；`unknown-registry`／`unknown-git` 保持
    `deny`，`allow-git = []` 保留。
22. **审计配置**：新建 `.cargo/audit.toml`，固化 `ignore = []`、
    `informational_warnings = ["unmaintained"]`、`severity_threshold = "low"` 与 yanked 检查；
    不设置 `[target]` 过滤，避免漏报跨平台告警。cargo-audit 0.23.0 的 `[advisories]` 不接受
    `warn_unused_ignores` 字段（实测 TOML 解析报 unknown field），故不写入；忽略项清理由
    cargo-deny 的 `unused-ignored-advisory = "deny"` 承担。
23. **工具版本**：CI 的 cargo-deny 由 0.22.2 升至 0.22.3（`[bans.build]` 新字段需实跑验证），
    cargo-audit 0.23.0 保持；两侧版本与证据在 CI 日志与 `artifacts/` 登记。

## 3. 形式审查（宪法原则 I）

本轮每个配置项都对应一个可复现矛盾：未生效的 CFG 与缺失的溢出/路径检查对应二进制加固缺口；
lint 空档对应本地与 CI 判定不一致；profile 未复评对应 ADR-109 的悬置条件；供应链配置偏宽
对应构建期代码执行面；取包策略对应解析与下载供应链。未以“行业最佳实践”作为采纳理由；
`rustc -C help`、`rustfmt --print-config default`、PE Load Config 探针与源码计数均为一手证据。

## 4. 正负和解（宪法原则 II）

- **正面**：Windows 产物获得真实 CFG 函数表、帧指针与 C 依赖栈保护；release 行为与测试
  对齐（溢出检查）并去除构建路径；lint 覆盖面扩展到文档、可见性、`Debug`、`unwrap` 与
  抑制理由；供应链扫描覆盖构建脚本载荷、dev 许可证与 advisory 忽略治理；取包路径具备
  冷却期与 TLS 下限。
- **负面与代价**：
  - CFG、帧指针、栈保护与 `overflow-checks` 带来小幅运行时开销与二进制增长；
  - `thin` LTO 与 `codegen-units = 1` 增加 release 构建时间与内存；`release-symbols` 增加
    CI 构建时长与归档体积；
  - `missing_docs`、`missing_crate_level_docs`、`unreachable_pub`、
    `missing_debug_implementations`、`unwrap_used`、`let_underscore_drop` 带来大量源码清理，
    并可能触及公开 API 的可见性与 `Debug` 输出；
  - 构建脚本白名单与许可证 allow 列表需要随依赖更新评审；7 天发布冷却期会延迟安全修复；
  - 95% 许可证置信度与未使用许可拒绝可能使存量依赖需要逐项校准。
- **承担者**：release 构建时间与内存由本地与 CI runner 承担；源码清理由各 crate 维护者承担；
  白名单与许可校准由供应链负责人承担；文档补齐由各 crate 维护者承担。
- **和解理由**：所有代价均为一次性或有界维护成本，且用户明确要求“不计成本、力求最佳”；
  安全收益持续存在于产物与门禁。对 `missing_debug_implementations` 保留脱敏实现与带理由
  豁免的出口，避免以安全为名泄露凭据。

## 5. 三重时间

- **过去来源**：ADR-069 的 `unused_dependencies` 复审条件；ADR-109 的“LTO 未测量”悬置；
  ADR-141 的 LLVM-only 铁律；ADR-148 的 unmaintained／unsound 评估；2026-12-31 的配置审计。
- **现在证据**：Rust 1.101 官方文档与本机工具行为；CFG x86_64 探针（函数表 592 项）；
  ARM64 链接器参数接受；rustfmt 1.12 稳定性标记；`cargo tree --duplicates` 的重复版本计数；
  现有 CI 的 fmt／clippy／rustdoc／deny／audit 命令。
- **将来失效条件**：工具链升级改变默认值或 lint 集合；Cargo 配置键被移除或语义变化；
  依赖图变化使白名单／许可证列表漂移；上游修复 ADR-148 所列依赖；ARM64 原生 CI 不通过。

## 6. 0 信任校验

- 配置键与默认值以官方文档与本地 `rustc`／`cargo`／`rustfmt`／`clippy-driver` 输出为准，
  不采信二手摘要；
- CFG 结论以 PE Load Config 与反汇编实测为准：单加编译选项不生成函数表，链接参数同加后
  函数表出现且探针可运行；ARM64 由 `windows-11-arm` 原生 CI 的符号 artifact 与安装验证
  取得函数表及运行证据（见 §10）；
- `-C stack-protector` 的不可用性以 `rustc -C help` 与实测错误为准；
- `format_code_in_doc_comments` 的稳定性以 rustfmt 1.12 源码 `create_config!` 稳定性标记为准；
- lint 命中数由源码检索与编译诊断共同核对，未以抽样代替全量门禁。

## 7. 公理映射

本 ADR 不新增公理条目，硬约束归入既有公理并由现有门禁承载：

- LLVM-only 与 gnullvm 工具链：`COH-A4-04`（`toolchain-llvm-only`）；
- 零 unsafe 与内存纪律：`COH-A5-01`（`unsafe_absent`）；新增 unsafe 相关 lint 为其冗余防线；
- ADR 可修订性与复审触发：`COH-A8-01`（`adr-limits`）、`COH-A8-02`（复审触发表述）、
  `COH-H-07`（编号唯一连续）；
- 文档文风与编码卫生：`COH-H-01`（EOL/BOM）、`COH-H-02`（`docs-style`）；
- 规则层级与门禁一致性：`COH-M1-06` 与 `COH-H-05`（`workflows`）。

## 8. 已知限制与失效条件（含复审触发，绑定命令与判定规则）

1. **ARM64 CFG 运行证据**：`build-release` 的 `package-arm64-release` 与
   `package-arm64-release-symbols` 在 `windows-11-arm` 原生 runner 已通过（run
   `53102976357`）；符号 artifact 的 PE Load Config 为 `GuardCFFunctionCount = 7113`、
   `GuardFlags = 0x10500`（`CF_INSTRUMENTED | CF_FUNCTION_TABLE_PRESENT`），安装验证的
   `--version`／`doctor --json`／`db stats --json` 与 TUI／Web 冒烟均通过。若后续
   `cargo build --profile release --target aarch64-pc-windows-gnullvm` 或
   `cargo test --target aarch64-pc-windows-gnullvm` 因 CFG 失败 → 立即移除 ARM64 目标段的
   CFG rustflags，仅保留 amd64，并在本 ADR 追加修订记录。
2. **C 依赖栈保护可能破坏构建**：若 `cargo build --locked --workspace` 或
   `cargo test --locked --workspace` 在 `ring`／`aws-lc-sys` 等 C 依赖上失败且非仓库内可修 →
   复审 `[env]` 的 `CFLAGS_*`／`CXXFLAGS_*`，缩小目标或回退，并记录失败日志。
3. **取包策略可能阻断镜像或安全更新**：若 `cargo fetch --locked`／`cargo update` 因 TLS 最低
   版本、吊销检查或 7 天冷却期失败 → 复审 `[http]`／`[registry]` 设置；出现需在冷却期内升级的
   安全公告时，由用户批准临时缩短窗口并修订本 ADR。**2027-01-01 实际发生**：RUSTSEC-2026-0752
   的修复版 zbus 5.19.3／6.12.0 发布仅 3—6 小时，被 7 天冷却期阻挡；按用户批准的安全优先口径
   以一次性环境变量 `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow` 执行精确升级，配置文件窗口
   不变，记录见 ADR-148 §7 与下文 §9。
4. **release 构建预算**：`thin` LTO 与 `codegen-units = 1` 后的 CI 体积与时间已在
   `build-release` run `53102976357` 回填（amd64 主程序 30,486,528 字节 ≈ 29.07 MiB，
   11m32s；arm64 主程序 27,541,504 字节，9m04s；详见 §10）；CI 峰值内存未采样，标
   `[待验证]`。若体积 > 40 MiB 或 CI 超时／内存不足 → 复审 profile（回退 `lto = false`
   或 `codegen-units = 16`）并更新 ADR-109。
5. **符号归档链路**：`cargo build --locked --profile release-symbols -p whcode-bin --bin whcode`
   已在 amd64 与 arm64 两条 CI lane 归档成功（run `53102976357`，见 §10）；归档形式为
   未剥离可执行文件 zip，不包含在发布包内。若后续产物无法归档、体积超限或无法符号化回溯 →
   复审归档格式（或改为 `llvm-objcopy` 分离调试段）与 CI 步骤；不得以未经验证的归档声称可回溯。
6. **严格 lint 的清理边界**：若 `cargo clippy --locked --workspace --all-targets -- -D warnings`、
   `cargo doc --locked --workspace --no-deps` 或 `cargo test --locked --workspace` 因新增 lint
   失败 → 逐项修复；确需豁免的公开项必须使用带 `reason` 的 `#[expect(..., reason = "...")]`，
   凭据／令牌／私钥类型不得直接 `derive(Debug)`，须手写脱敏实现。
7. **供应链配置漂移**：`cargo deny check` 若因构建脚本白名单缺项、未使用许可项或许可证置信度
   失败 → 评审后更新白名单／allow 列表／bypass 校验和并记录理由；`[licenses]` 与
   `[advisories]` 的放宽必须由用户批准并在本 ADR 或 ADR-148 修订记录登记。
8. **工具版本漂移**：`cargo deny --version` 低于 0.22.3 或 `cargo audit --version` 低于 0.23.0 →
   复审 `.github/workflows/platform-verification.yml` 的安装版本、缓存键与证据。
9. **配置键稳定性**：`cargo metadata` 或 `cargo build --locked` 对 `.cargo/config.toml`／
   `Cargo.toml` 报未知键或弃用键 → 以当前锁定工具链 1.101.0 的官方文档核对并修订。
10. **复审命令清单**：`cargo fmt --all --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、
    `cargo clippy --locked -p whcode-dev --bin whcode-xtask --features assets,web-smoke,web-cdp,bench-measure,gui-probe --all-targets -- -D warnings`、
    `cargo clippy --locked -p whcode-runtime --lib --features runtime-js --offline -- -D warnings`、
    `cargo test --locked --workspace -- --skip extreme_scale`、
    `RUSTDOCFLAGS='-D warnings' cargo doc --locked --workspace --no-deps`、
    `cargo deny check`、`cargo audit --deny yanked`、`cargo build --locked --profile release-symbols -p whcode-bin --bin whcode`、
    `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coherence --phase pre`、
    `whcode-xtask adr-limits`、`whcode-xtask workflows`；任一失败即触发对应条款复审。
    全 feature 组合两条命令为 §10 第三轮失败的闭环条件：CI 以 `--features web-smoke`／
    `bench-measure`／`web-cdp`／`gui-probe`（及 `assets`）构建 xtask 与 runtime，本地默认
    组合不覆盖（2027-01-01 实测 36 处命中，已修复并纳入清单）。
11. **rustfmt 键的警告**：stable rustfmt 1.12 对显式 `unstable_features = false` 发出 nightly-only
    警告，故该键不写入 `rustfmt.toml`（默认即 false）；若上游改为静默接受，可显式写回并在本 ADR
    追加记录。

## 9. 实施与本地验证记录（2027-01-01）

- **门禁结果（本机，Windows 11 amd64／x86_64-pc-windows-gnullvm，Rust 1.101.0）**：
  `cargo fmt --all --check` 通过；`cargo clippy --locked --workspace --all-targets -- -D warnings`
  通过；`RUSTDOCFLAGS='-D warnings' cargo doc --locked --workspace --no-deps` 通过；
  `cargo test --locked --workspace -- --skip extreme_scale` 退出码 0（6 分 44 秒，89 个测试
  目标全部 ok、0 FAILED）；`cargo deny check`（advisories／bans／licenses／sources）全部 ok；
  `cargo audit --deny yanked` 退出码 0（5 条 ADR-148 已登记的 unmaintained informational
  warning）；`whcode-tests` 的 `layout`（6/6）与 `layering`（6/6）通过；`whcode-xtask` 的
  `docs-style`、`adr-limits`、`eol`、`workflows`、`check-actions`、`arch-check`、`coherence --phase pre`
  全部通过。CI 结论仍以 Actions 日志与 artifact 为准（ADR-037）。
- **CFG 证据**：`cargo build --locked -p whcode-bin --bin whcode`（63 秒）产出的
  `target/debug/whcode.exe` 的 PE Load Config 为 `GuardCFFunctionTable` 非零、
  `GuardCFFunctionCount = 10033`、`GuardFlags = 0x10500`（含 `CF_FUNCTION_TABLE_PRESENT`
  与 `CF_INSTRUMENTED`）；release 产物 `GuardCFFunctionCount = 7162`。
- **C 依赖栈保护证据**：`aws-lc-sys` 的 cc 构建脚本输出与 fingerprint 记录
  `CFLAGS_x86_64_pc_windows_gnullvm = Some(-fstack-protector-strong)`；`ring` 抽样 40 个 C
  目标文件有 7 个引用 `__stack_chk_fail`，`aws-lc-sys` 抽样 300 个目标文件有 29 个引用
  `__stack_chk_fail`（非全量计数，结论限定为“已进入 C 编译并生效”）。
- **release profile 实测**：`cargo build --release --locked -p whcode-bin --bin whcode`
  用时 332 秒，`target/release/whcode.exe` 30,486,528 字节（约 29.07 MiB，≤ 40 MiB 预算）；
  `--profile release-symbols` 用时 485 秒，`target/release-symbols/whcode.exe` 324,088,320 字节
  （约 309.11 MiB），`target/release-symbols` 约 2.4 GiB；符号 artifact 仅由 CI 归档，不进入发布包。
  CI 上 Windows 与 ARM64 的耗时、体积与 artifact 上传已在 §10 回填；CI 峰值内存未采样，
  按 §8 第 4 条标 `[待验证]`。
- **清理范围**：`unreachable_pub` 将二进制／测试内部模块的 `pub` 收窄为 `pub(crate)`；
  `let_underscore_drop` 对清理调用改为绑定或块作用域（GUI 渲染冒烟用测试辅助 `discard`
  立即释放临时值并结束借用）；`missing_debug_implementations` 的手写 `Debug` 对
  凭据、令牌、会话标识、批准请求、SSH 主机密钥、HTTP bearer、OAuth client secret/state
  等字段只输出计数、布尔或 `<redacted>`；`unwrap_used` 的 5 处生产代码 `unwrap` 改为
  显式 `let-else`／缺失分支处理。`cargo-deny` 白名单含 70 个名称；`libloading` 测试 DLL 的
  bypass 使用 SHA-256，其余上游测试／文档脚本按 crate 路径 glob 放行，未放行任何 build.rs
  本体。

## 10. GitHub Actions 远端验证与修复记录（2027-01-01）

按 ADR-037，远端结论只取完成的运行号，被 `concurrency` 取消的运行不作证据。本批共四轮
`platform-verification` 与三轮 `build-release`，另有一次回填提交后的 docs-only 复核；
最终结论如下：

| 运行 | 类型 | 提交 | 结论 | 证据身份 |
|---|---|---|---|---|
| `53091186709` | platform-verification | `101b37ba` | failure | 首轮，Windows 引导链接失败，不作结论 |
| `53091214050` | build-release | `101b37ba` | failure | 首轮，Windows 引导链接失败，不作结论 |
| `53098979372` | platform-verification | `0c88c4e6` | failure | 第二轮，feature 门控 lint 与 FreeBSD 缺 git，不作结论 |
| `53098983432` | build-release | `0c88c4e6` | failure | 第二轮，Web 冒烟编译命中 feature lint，不作结论 |
| `53102970691` | platform-verification | `362ad8b7` | failure | 第三轮，仅 FreeBSD VM 缺 git 失败，不作结论 |
| `53102976357` | build-release | `362ad8b7` | **success** | Windows amd64／ARM64、release-symbols 双架构、FreeBSD 交付 lane 全绿 |
| `53108286149` | platform-verification | `9e057f89` | **success** | 全平台门禁、全量测试、measurements、supply-chain 与 FreeBSD 硬门禁全绿 |
| `53114966128` | platform-verification | `92dfba66` | **success** | 回填提交的 docs-only 复核：`triage`、`docs-gates`、`supply-chain`（rustdoc 断链门禁）success，其余 job 按 triage 跳过 |
| `53126767551` | platform-verification | `af23052f` | **success** | 补遗提交（含 `.cargo/config.toml` 与 `deny.toml` 注释）触发的全量路径复核：8 个活动 job 全绿 |

补遗提交（`92dfba66` 起）之后的文档级提交若仅触发 docs-only 复核，不再逐条登记本表；
本表以最新全量路径运行（当前为 `53126767551`）与最近一次 `build-release`（`53102976357`）
作为现行结论锚点。

四轮失败根因与修复（均为本地 Windows 默认 feature 组合未能覆盖的远端差异）：

1. `0c88c4e6`：CI 引导构建 `whcode-xtask` 用 rustup 自带 `rust-lld`（`lld -flavor gnu`），
   不接受 clang 驱动语法 `-Wl,/guard:cf`，在 build script 链接阶段报 `unknown argument`。
   5 处引导步骤改为 `RUSTFLAGS="-C control-flow-guard=yes -C force-frame-pointers=yes"`
   覆盖，仅保留编译期选项；正式主体构建仍由 `.cargo/config.toml` 的完整 rustflags 经
   llvm-mingw clang 生成 CFG 函数表。同批以 `#[cfg(not(unix))]`／
   `#[cfg(target_os = "windows")]` 修复 `whcode-platform` 在 Linux／FreeBSD 下
   `warnings = "deny"` 的两处命中（`create_private_file` 导入与 `HKCU_FONTS_KEY_FULL` 常量）。
2. `362ad8b7`：`--features web-smoke`／`bench-measure`／`web-cdp`／`gui-probe`／`assets`
   下 xtask 有 33 处 `let_underscore_drop` 与 4 处遗留死代码。将 33 处 `let _ = expr;`
   改为语义等价的 `drop(expr);` 以保持立即释放，删除 3 个未使用 `unique` 变量与
   `unique_suffix` 函数；本地以全 feature 组合 clippy 复核通过。
3. `9e057f89`：FreeBSD VM 的 `prepare` 未安装 `git`，导致
   `reference_baseline::tests::check_mode_detects_upstream_change` 的 `git init` 启动失败；
   在 latest pkg 清单补 `git`（store 与 process-group 三门此前均为 GO）。

远端产物实测（`build-release` `53102976357`，证据文件
`artifacts/rust-toml-hardening-2027-01-01.txt` 第 7 节）：

- CFG：amd64 `GuardCFFunctionCount = 7160`、arm64 `7113`，两者
  `GuardFlags = 0x10500`（`CF_INSTRUMENTED | CF_FUNCTION_TABLE_PRESENT`），取自
  `whcode-symbols-windows-amd64`（artifact `18386983135`）与
  `whcode-symbols-windows-arm64`（artifact `18387301601`）的 PE Load Config。
- 体积与时间：amd64 主程序 30,486,528 字节（≈29.07 MiB，≤ 40 MiB）、zip 34,572,100 字节、
  `package-amd64-release` 11m32s；arm64 主程序 27,541,504 字节、zip 32,613,173 字节、
  `package-arm64-release` 9m04s；符号 zip amd64 72,147,784 字节（11m45s）、arm64
  71,094,869 字节（6m29s）；`package-freebsd-amd64-release` 39m42s success。
- 运行验证：amd64／arm64 的 `install-verify-windows-*` 三条命令（`--version`、
  `doctor --json`、`db stats --json`）与 TUI／Web 冒烟 JSON 全部通过；
  `platform-verification` `53108286149` 的 `platform-freebsd`、`platform-windows`、
  `platform-windows-arm64`、`supply-chain`、`measurements`、`contract-tests`、
  `platform-openbsd`、`platform-dragonfly` 全部 success（`docs-gates` 按 triage 跳过）。
- 仍未取得：CI 峰值内存未由发布 lane 采样，按 §8 第 4 条标 `[待验证]`。
