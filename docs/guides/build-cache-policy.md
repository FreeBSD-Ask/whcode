# 构建体积、缓存与清理政策

- **日期**：2026-12-01 | **依据**：ADR-109、任务书 v4 修订 TB-14、NFR-226、AGENTS §7.2
- **强制级**：所有本地构建、CI 缓存与清理批次

## 1. Profile 策略

| Profile | 设置 | 目的 |
|---|---|---|
| dev | `debug = "line-tables-only"` | 保留文件/行号，去掉完整 DWARF，降低 `target/debug` |
| release | `strip = "symbols"`、`lto = "thin"`、`codegen-units = 1`、`overflow-checks = true`、`trim-paths = "object"` | 去符号、跨 crate 优化、溢出显式失败、净化构建路径 |
| release-symbols | `inherits = "release"`、`debug = 2`、`strip = "none"` | 仅用于 CI 归档发布符号，不随发布包分发 |
| 默认 | 不设 dev 依赖预优化（`opt-level = 0`） | 控制首次编译时间与 `target/` 体积 |

需要变量级调试时临时覆盖：`CARGO_PROFILE_DEV_DEBUG=2 cargo build`。发布符号由 CI
使用 `cargo build --locked --profile release-symbols -p whcode-bin --bin whcode` 归档保留；
不得以“strip 后无法回溯”为由取消 strip 而不走 ADR。release 的显式默认值
（`opt-level = 3`、`incremental = false`、`rpath = false`、`debug-assertions = false`、
`panic = "unwind"`）与上述项共同由 ADR-149 固定；LTO 后的 CI 时间与体积证据已在
`build-release` `53102976357` 回填（amd64 主程序 30,486,528 字节、11m32s；arm64
27,541,504 字节、9m04s；符号 artifact 双架构归档成功，详见 ADR-149 §10），CI 峰值
内存未采样，标 `[待验证]`。

## 2. 构建目录与缓存

- 每个检出只用仓库根 `target/`；不得在检出内创建第二构建目录。
- 外部设置 `CARGO_TARGET_DIR` 时，构建证据必须记录其值；跨工作树共享 `target/` 不采纳。
- CI Cargo 缓存键至少含：`os`、`rustc -Vv` 哈希、目标三元组、`Cargo.lock` 哈希、feature 集。
- DuckDB 与工具链下载缓存：`vendor/duckdb/.cache`、`runner.temp/whcode-toolcache`；
  只保留当前版本，旧版本按清理批次回收。
- 不引入 sccache／远程缓存；新增缓存层须 ADR。

## 3. 清理触发与执行

触发条件（任一满足）：

1. `target/` 合计 > 60 GiB；
2. TEMP 下 `whcode-*` 残留 > 200 个；
3. 任务收口或发布打包前；
4. 连续两次构建出现无法解释的增量差异。

执行：

```powershell
cargo run -p whcode-dev --bin whcode-xtask -- cache report
cargo run -p whcode-dev --bin whcode-xtask -- cache prune            # dry-run
cargo run -p whcode-dev --bin whcode-xtask -- cache prune --apply    # xtask 在 target 外时执行 cargo clean；在 target 内会拒绝
cargo clean                                                          # Windows 下 xtask 自身在 target 内时的显式替代
cargo run -p whcode-dev --bin whcode-xtask -- clean --scope all                          # 全 scope 报告（dry-run）
cargo run -p whcode-dev --bin whcode-xtask -- clean --scope all --apply --record         # 执行并落证据
```

`cache prune` 当前清理整个 `target/`（含 release）；需要只清 debug 时先扩展工具并补测试，
不得手动删目录绕过。通过 `cargo run` 调用时 xtask 位于 `target/debug`，Windows 不允许
`cargo clean` 删除运行中的可执行文件；工具检测到自身在 `target/` 内会返回 2 并提示直接
运行 `cargo clean`，不复制自身、不启动动态路径进程。`cargo clean` 与构建并发时可能失败，
失败即报错、不静默。

## 4. 不清理对象

- `artifacts/` 证据；
- `local/` 凭据（`sensenova.env`）、长期验证工具与考据数据；
- `vendor/` 构建依赖与 DuckDB 载荷（重新取得需联网）；
- 历史 ADR、CHANGELOG 与发布证据。

## 5. 证据

清理批次落 `artifacts/clean-run-*.json`（现有脚本）或 `artifacts/build-cache-*.json`
（Rust 工具），记录：清理前/后体积、释放量、失败/阻塞项、命令与时间。`cache report`
的输出可直接作为证据附件。未测量项标 `[待验证]`。

## 6. 复审触发

1. release `whcode.exe` > 40 MiB；
2. `target/` > 60 GiB；
3. `cache report` 失败或数值不可读；
4. CI 缓存命中率持续低于 50%；
5. Rust 工具链或 Cargo profile 语义变化；
6. `cargo build --locked --profile release-symbols -p whcode-bin --bin whcode` 失败或符号归档不可用；
7. `thin` LTO 与 `codegen-units = 1` 后 CI 时间或内存超限，或 release 主程序超过 40 MiB。
