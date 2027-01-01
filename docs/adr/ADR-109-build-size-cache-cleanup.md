# ADR-109：构建体积、缓存与及时清理

- **状态**：已批准（2026-12-01，用户指令：“想办法减少，及时清理，统一 rust 的构建体积，缓存等。并立刻进行”）
- **关联**：任务书 v4 修订 TB-14；NFR-211（资源占用）、NFR-215（资源纪律）、NFR-226
  （构建体积与缓存预算）；AGENTS §7.2（清理机制）；ADR-025（资源预算）；ADR-026（原生 GUI）；
  `docs/guides/build-cache-policy.md`
- **上游依据**：Cargo Book《Profiles》《Build cache》；Rust 1.100 `rustc -C debuginfo`
  文档；GitHub Actions cache 文档；仓库 2026-12-01 体积测量。

## 1. 问题

2026-12-01 清理前，仓库根 `target/` 约 63 GiB，其中 `target/debug` 约 61 GiB，
`target/release` 约 2.6 GiB，release 主程序 32 MiB；`Cargo.toml` 没有显式 profile。
同时 TEMP 下 `whcode-*` 残留 382 个（0.60 GiB），`local/` 下载缓存与旧脚本对象约 0.64 GiB。
现状带来四个问题：

1. 磁盘与备份压力大，跨工具复制/扫描变慢；
2. 调试构建保留完整 DWARF，体积与增量写放大；
3. release 包含符号表，发布包偏大；
4. 清理依赖人工记忆与 Python 脚本，阈值、证据与构建缓存键没有统一口径。

## 2. 决策

1. **Profile 体积策略**：
   - `[profile.dev] debug = "line-tables-only"`：保留文件/行号，去掉完整变量级 DWARF；
   - `[profile.release] strip = "symbols"`：发布主程序去符号；
   - 不默认开启 LTO 或 `codegen-units = 1`：构建时间成本未测量，先不加；
   - release 主程序预算 ≤ 40 MiB（未压缩），超出触发复审。
2. **单一构建目录**：每个检出只用仓库根 `target/`；跨工作树共享 `target/` 不采纳
   （并发写冲突与缓存污染风险高于收益）。外部设置 `CARGO_TARGET_DIR` 时必须在证据中记录。
3. **缓存键统一**：CI Cargo 缓存键至少含 `os`、`rustc -Vv` 哈希、目标三元组、
   `Cargo.lock` 哈希与 feature 集；DuckDB／工具链下载缓存保留最近版本，旧版本按清理批次回收。
   不引入 sccache 或远程缓存；如引入须新 ADR。
4. **清理门禁**：沿用 AGENTS §7.2 阈值（`target/` > 60 GiB、TEMP `whcode-*` > 200、
   任务收口/发布前、不可解释增量差异）；清理默认 dry-run，显式 `--apply` 执行，
   保留 `artifacts/`、`local/` 凭据与长期工具、`vendor/`；结果落证据文件。
5. **Rust 工具**：新增 `whcode-xtask cache report` 与 `cache prune [--apply]`：
   - `report` 输出 `target/`、`debug/`、`release/`、主程序体积；
   - `prune` 默认 dry-run；`--apply` 调用 `cargo clean`，报告释放量；
   - 工具不链接 DuckDB、不依赖内部 crate；在 `clean.py` 完全迁移前并存，判定以 Rust 工具为准。
6. **证据**：清理前后体积、release 体积、CI 缓存键与缓存命中率写入
   `artifacts/build-cache-<date>.json` 或文本；未测量项标 `[待验证]`。

## 3. 后果

- **正面**：debug 体积显著下降；release 包更小；清理有阈值、工具与证据；缓存键统一降低
  错误命中风险；与“全仓 Rust 工具链”方向一致。
- **负面**：`line-tables-only` 降低变量级调试能力；strip 后发布包不能直接符号化回溯；
  清理删除增量缓存，下一次构建变慢。承担者是开发者与发布维护者。
- **和解**：需要完整调试时用 `CARGO_PROFILE_DEV_DEBUG=2` 临时覆盖；发布符号由 CI 归档；
  清理只在阈值触发且显式 `--apply`；CI 构建时间用缓存键统一后测量。

## 4. 已知限制与失效条件

- `line-tables-only` 的调试能力取决于平台与调试器；Windows 上部分变量查看会退化，
  不得把它表述为“完整调试信息”。
- `strip = "symbols"` 只作用于 release 主程序目标；第三方 DLL（如 `duckdb.dll`）与
  调试符号归档策略需在发布流程中另行确认，本 ADR 不覆盖。
- `cargo clean` 会删除整个 `target/`（含 release）。`cache prune --apply` 当前不区分
  profile；若需只清 debug，须扩展工具并补测试，不得用“手动删目录”绕过。
- Windows 下通过 `cargo run` 调用 `cache prune --apply` 时，xtask 自身位于 `target/debug`，
  `cargo clean` 无法删除运行中的可执行文件（os error 5）。工具检测到自身在 `target/` 内即
  返回 2 并提示直接运行 `cargo clean`；不复制自身、不启动动态路径进程（Mimosa 命令注入
  拦截后的保守实现）。直接 `cargo clean` 由维护者显式执行并落证据。
- 清理与构建并发时，`cargo clean` 可能失败或与构建竞争；工具不实现进程检测，
  以 Cargo 自身锁与失败码为准，失败即报错、不静默。
- CI 缓存命中率未取得；缓存键统一不等于命中率提升，须在 CI 运行后回填。
- 体积预算 40 MiB 是当前测量后的候选值；依赖增长或工具链变化会失效，复审触发见任务书。

## 5. 复审触发

1. `ls -l target/release/whcode.exe` > 40 MiB ⇒ 复审 profile 与依赖体积。
2. `du -sh target` > 60 GiB ⇒ 执行清理并复审阈值与缓存策略。
3. `cargo run -p whcode-dev --bin whcode-xtask -- cache report` 失败或数值不可读 ⇒ 复审工具。
4. CI 缓存命中率持续低于 50% ⇒ 复审缓存键与恢复路径。
5. Rust 工具链或 Cargo profile 语义变化 ⇒ 复审本 ADR。

## 6. 修订记录

- **2026-12-30（ADR-147，用户逐项确认）**：
  - §2.5 的清理工具口径由 ADR-147 接管：`whcode-xtask clean` 与 `cache` 统一为配置驱动引擎；旧 `--scope`
    取值与 `cache report`／`prune` 保持兼容；缓存根默认改为仓库内 `local/toolcache`（`--cache-dir` 与
    `WHCODE_TOOLCACHE` 优先，CI 显式导出 runner 临时目录不受影响）；删除 `clean.py` 时代“Python 对齐”与
    以任意 `cargo.exe` 判定活跃构建造成自锁的旧语义，改为以正在编译的 `rustc.exe`／`rustdoc.exe`／
    `cargo-clippy.exe` 判定活跃构建，运行中的工具自身可执行文件列为受保护跳过并单独计数。
  - §2.3 的 CI 缓存键“至少含 os、rustc、目标三元组、`Cargo.lock` 与 feature”在 ADR-147 中落为具体键格式
    与 `build-info --json` 单一事实源；继续**不缓存 `target/`**（ADR-082 §5 单键 >2 GB 撤回约束）。
  - §4 的“`cache prune --apply` 当前不区分 profile”限制保持登记；复审触发见 ADR-147 §5。
- **2027-01-01（ADR-149，用户“全部批准建议”）**：
  - §2.1 的 profile 体积策略由 ADR-149 更新：release 增加 `lto = "thin"`、
    `codegen-units = 1`、`overflow-checks = true`、`trim-paths = "object"`，并显式写出
    `opt-level = 3`、`incremental = false`、`rpath = false`、`debug-assertions = false`；
    原“不默认开启 LTO 或 `codegen-units = 1`”仅作 2026-12-01 的历史决策保留，不再执行。
  - 新增 `[profile.release-symbols]`（`inherits = "release"`、`debug = 2`、`strip = "none"`）
    供 CI 归档发布符号；dev 仍为 `debug = "line-tables-only"`，不设 dev 依赖预优化。
  - 40 MiB release 体积预算与 60 GiB `target/` 阈值不变；LTO 后的 CI 时间与
    release 体积已在 `build-release` `53102976357` 回填；CI 峰值内存未采样，
    按 ADR-149 §8 第 4 条标 `[待验证]`。
  - 复审触发追加：`cargo build --locked --profile release-symbols -p whcode-bin --bin whcode`
    失败、CI Windows job 超时或内存不足、`target/release/whcode.exe` 超过 40 MiB。
  - **本地实测（2027-01-01）**：release 构建 332 秒，主程序 30,486,528 字节（约 29.07 MiB，
    满足 ≤ 40 MiB）；release-symbols 构建 485 秒，符号可执行文件 324,088,320 字节，
    `target/release-symbols` 约 2.4 GiB；CFG 函数表 debug 10033 项／release 7162 项。
  - **远端实测（2027-01-01，`build-release` `53102976357`，提交 `362ad8b7`）**：
    amd64 release package 11m32s，主程序 30,486,528 字节（本地与 CI 完全一致，≤ 40 MiB），
    zip 34,572,100 字节；arm64 release package 9m04s，主程序 27,541,504 字节，
    zip 32,613,173 字节；release-symbols amd64 11m45s（zip 72,147,784 字节）、
    arm64 6m29s（zip 71,094,869 字节），两条符号 artifact 均已上传；
    `package-freebsd-amd64-release` 39m42s success。CI 峰值内存未采样，标 `[待验证]`。
- **2027-01-01（ADR-149 配套文档）**：`docs/guides/build-cache-policy.md` 的 profile 表已同步。

