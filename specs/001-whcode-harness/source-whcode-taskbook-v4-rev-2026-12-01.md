# WHCode 技术任务书 v4 修订：构建体积、缓存与及时清理（2026-12-01）

**状态**：已登记（2026-12-01 用户指令：“想办法减少，及时清理，统一 rust 的构建体积，缓存等。并立刻进行”）

**基线**：`source-whcode-taskbook-v4-zcode40-alignment.md`（v4，2026-11-30）。本修订只
新增 TB-14；v4 其余条目继续有效。冲突时就 TB-14 覆盖范围以本文件为准。

**依据**：用户 2026-12-01 指令；ADR-109；NFR-211（资源占用）、NFR-215（资源纪律）、
NFR-226（构建体积与缓存预算）；`docs/guides/build-cache-policy.md`；
`docs/guides/rust-toolchain-policy.md`。

## 0. 摘要

| 条目 | 主题 | 目标 |
|---|---|---|
| TB-14 | 构建体积、缓存与清理 | 明确 profile 体积策略；每检出单一 `target/`；缓存键统一；超阈值及时清理；Rust 工具报告与清理 |

## 1. 事实基线（2026-12-01，清理前）

| 事实 | 取值 | 证据 |
|---|---|---|
| 仓库根 `target/` | 约 63 GiB（`du`）；clean dry-run 计 64.53 GiB | `du -sh target`、`clean.py --scope all` |
| `target/debug` | 约 61 GiB | `du -sh target/debug` |
| `target/release` | 约 2.6 GiB | `du -sh target/release` |
| release 主程序 | `whcode.exe` 32 MiB | `ls -lh target/release/whcode.exe` |
| `[profile.*]` | `Cargo.toml` 无显式 profile | `grep '^\[profile' Cargo.toml` |
| 临时目录 `whcode-*` | 382 个、0.60 GiB | clean dry-run |
| `local/` 脚本与下载缓存 | 6 个脚本对象 0.29 GiB；4 个下载对象 0.35 GiB | clean dry-run |
| 工作树 | 单检出；`target/` 为仓库内默认目录 | `git worktree list` |

**未取得**：清理后单次全量构建的 `target/` 体积（需重建后测量）；release strip 后的
二进制体积与运行验证；CI 缓存命中率。

## 2. TB-14：构建体积、缓存与及时清理

### 2.1 规范性要求

1. **Profile 体积策略**：
   - `[profile.dev] debug = "line-tables-only"`：保留行号回溯，去掉完整 DWARF，降低
     `target/debug` 体积；
   - `[profile.release] strip = "symbols"`：发布包去除符号表；不得同时开启会显著增加
     构建时间且未测量的 LTO／`codegen-units = 1`；
   - release 主程序体积预算 **≤ 40 MiB（未压缩）**；超出即触发复审，不得静默放宽。
2. **单一构建目录**：每个检出只使用仓库根 `target/`；不得在检出内再造第二构建目录。
   `CARGO_TARGET_DIR` 如被外部设置，必须在证据中记录；CI 缓存路径与键必须与 `target/`
   同源。跨工作树共享 `target/` 不采纳（并发写冲突与缓存污染风险高于收益）。
3. **缓存统一**：
   - Cargo 构建缓存：`target/`；CI 键至少含 `os`、`rustc -Vv` 哈希、目标三元组、
     `Cargo.lock` 哈希与 feature 集；
   - DuckDB／工具链下载缓存：`vendor/duckdb/.cache`、`runner.temp/whcode-toolcache`，
     保留最近版本；旧版本目录按清理批次回收；
   - 不引入 sccache／远程缓存等新依赖；如引入须先 ADR。
4. **及时清理**：
   - 触发条件沿用 AGENTS §7.2：`target/` > 60 GiB；TEMP 下 `whcode-*` > 200 个；任务收口
     或发布打包前；连续两次构建出现无法解释的增量差异；
   - 清理必须显式 `--apply`，默认 dry-run；执行前确认无活跃构建（工具在自身位于
     `target/` 内时拒绝；其他并发由 `cargo clean` 失败暴露，不静默）；`artifacts/` 证据、
     `local/` 凭据与长期工具、`vendor/` 载荷不清理；
   - 清理结果落 `artifacts/clean-run-*.json`（现有 `clean.py --record`）或
     `artifacts/build-cache-*.json`（Rust 工具），记录释放量与失败项。
5. **Rust 工具**：`whcode-xtask cache report` 输出 `target/`、`debug/`、`release/` 与主程序
   体积；`whcode-xtask cache prune [--apply]` 默认 dry-run，`--apply` 在 xtask 位于
   `target/` 外时调用 `cargo clean`，位于 `target/` 内时因 Windows 自删除限制返回 2 并
   提示直接 `cargo clean`。工具不链接 DuckDB、不依赖内部 crate；在 `clean.py` 完全迁移前
   两者并存，判定以 Rust 工具为准。
6. **证据**：清理前后体积、release 体积、构建耗时与缓存键写入
   `artifacts/build-cache-<date>.json` 或文本；未测量项标 `[待验证]`。

### 2.2 验收判据

- [ ] `Cargo.toml` 含 `[profile.dev] debug = "line-tables-only"` 与
      `[profile.release] strip = "symbols"`；`cargo metadata` 可读。
- [ ] release `whcode.exe` ≤ 40 MiB；记录清理前后与构建后体积。
- [ ] `whcode-xtask cache report` 输出四类体积；`cache prune` 默认 dry-run，
      `--apply` 在 xtask 位于 `target/` 外时执行 `cargo clean` 并报告释放量；位于
      `target/` 内时返回 2 并提示直接 `cargo clean`。
- [ ] 清理批次落证据文件；`target/` 回落到阈值内；TEMP 残留与 `local/` 旧缓存按批次回收。
- [ ] CI 缓存键含 rustc／三元组／`Cargo.lock`／feature 输入；文档写明。
- [ ] 不引入新依赖；零 `unsafe`；不改变构建产物行为与确定性旗标。

### 2.3 正负和解

- **正面**：debug 体积显著下降，磁盘与备份压力降低；release 包更小；清理有阈值与工具，
  不靠人工记忆；缓存键统一减少“命中错误缓存”的风险。
- **负面**：`line-tables-only` 降低完整变量级调试能力；strip 后发布包无法直接符号化
  回溯（需保留未 strip 产物或调试符号归档）；清理会删除增量缓存，下一次构建变慢。
  承担者是开发者与发布维护者。
- **和解**：调试需要时可用 `CARGO_PROFILE_DEV_DEBUG=2` 临时覆盖；发布包符号由 CI
  归档保留；清理只在阈值触发且显式 `--apply`，并记录释放量。

### 2.4 三重时间

- **过去来源**：AGENTS §7.2 清理机制（2026-11-10 用户指令）、ADR-025 资源预算、
  ADR-082 证据节奏、`clean.py` 的四 scope 实现。
- **现在证据**：2026-12-01 体积测量（target 63 GiB、debug 61 GiB、release exe 32 MiB）；
  clean dry-run 402 个对象、65.78 GiB。
- **将来失效条件**：release 体积超 40 MiB、`target/` 再次超 60 GiB、Cargo profile 语义变化、
  CI 缓存提供方变化、引入 sccache 等新缓存层。

### 2.5 复审触发（绑定命令）

1. `ls -l target/release/whcode.exe` 超过 40 MiB ⇒ 复审 profile 与依赖体积。
2. `du -sh target` 超过 60 GiB ⇒ 执行清理并复审阈值与缓存策略。
3. `cargo run -p whcode-dev --bin whcode-xtask -- cache report` 失败或数值不可读 ⇒
   复审工具。
4. CI 缓存命中率持续低于 50% ⇒ 复审缓存键与恢复路径。
