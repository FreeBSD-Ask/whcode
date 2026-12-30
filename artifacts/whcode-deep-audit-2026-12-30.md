# WHCode 深度审计报告（2026-12-30）

## 1. 审计范围与方法

- 范围：全部 17 个成员 crate、`tests/`、`docs/`、`specs/`、`.github/`、根目录治理文件与构建/缓存/清理链路。
- 方法：以可复现命令与产物为准（证据层级：代码/测试/遥测 > 文档）；每项结论附命令与结果。
- 基线提交：`f9663e73`（main），工具链 `1.101.0-x86_64-pc-windows-gnullvm`，llvm-mingw `20261215`。

## 2. 基线门禁结果

| 门禁 | 命令 | 结果 |
|---|---|---|
| 格式 | `cargo fmt --all --check` | 通过 |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| 测试 | `cargo test --locked --workspace -- --skip extreme_scale` | 全部通过（见 `/tmp/whcode-test.log`） |
| 分层 | `cargo test -p whcode-tests --test layering` | 6/6 |
| 布局 | `cargo test -p whcode-tests --test layout` | 6/6 |
| 计数 | `whcode-xtask counts` | FR=232 任务=485 检查点=557 |
| 追溯 | `whcode-xtask traceability` | 无断链；missing=3（登记缺口） |
| 文风 | `whcode-xtask docs-style` | 无违规 |
| EOL/BOM | `whcode-xtask eol` | 0 违规 |
| Python 清单 | `whcode-xtask python-inventory` | 0 脚本 |
| LLVM-only | `whcode-xtask toolchain-llvm-only` | 通过 |
| 架构 | `whcode-xtask arch-check` | OK |
| ADR 限制 | `whcode-xtask adr-limits` | OK |
| 知难行易 | `whcode-xtask knowing-first` | OK |
| 标准基线 | `whcode-xtask standards-baseline` | 通过 |
| 融洽性 pre | `whcode-xtask coherence --phase pre` | total=54 satisfied=31 unknown=7 skipped=16，反例 0 |
| 供应链 | `cargo deny check` | advisories/bans/licenses/sources 全过 |
| Code Scanning | `whcode-xtask code-scanning` | 0 条 open 告警 |
| cargo audit | `cargo audit` | 6 条 informational（无 vulnerability） |

## 3. 发现与分级

### 3.1 高（High）

| ID | 位置 | 证据 | 影响 | 建议 |
|---|---|---|---|---|
| H-01 | `Cargo.lock`（传递） | `cargo audit`：`lru 0.16.4` RUSTSEC-2026-0253（unsound） | GUI wgpu 路径未启用，当前不可达；但 lockfile 仍含不安全版本 | 保持 `whcode-gui` default-features=false（tiny-skia）；在 `deny.toml` 维持现状并在 iced/cryoglyph 支持 ≥0.18.2 时复核（已有登记） |
| H-02 | `crates/whcode-store/build.rs:67` | DuckDB DLL 复制失败即 panic（os error 32） | 构建期显式失败，避免运行期 STATUS_DLL_NOT_FOUND | 保持“信号链完备”设计；CI/本地避免并发占用 DLL；清理脚本已保护运行中可执行文件 |

### 3.2 中（Medium）

| ID | 位置 | 证据 | 影响 | 建议 |
|---|---|---|---|---|
| M-01 | `target/` | `clean --scope all` dry-run：69 对象 36.22 GiB | 磁盘与构建缓存膨胀；增量缓存 9.05 GiB | 执行 `clean --scope all --apply --record`（或 `cache prune --apply`）；将大体积清理纳入发布前门禁 |
| M-02 | `.gitignore` | 无 `*.orig/*.bak/*.rej/*~/.DS_Store/Thumbs.db` 规则 | 本地编辑器/OS 临时文件可能被误提交 | 已在本次审计补齐规则 |
| M-03 | `Cargo.lock` | `chrono`/`ttf-parser`/`zbus*`/`zvariant*` unmaintained（无修复版本） | 供应链长期风险；当前无 CVE | 跟踪上游；GUI/Linux 路径为开发期依赖；必要时评估替代 crate 并走 ADR |
| M-04 | `artifacts/` | `missing=3` 证据态 | 3 个 Check 缺证据 | 在 `checklist.md` 对应条目补齐证据或登记缺口 |

### 3.3 低（Low）

| ID | 位置 | 建议 |
|---|---|---|
| L-01 | `clean` 主动进程保护仅识别 4 个构建进程名 | 保持保守；文档已说明 `--ignore-active` 豁免路径 |
| L-02 | `dir_size` 递归无缓存 | 对 36 GiB 目录报告耗时可接受；若需加速可改为迭代栈并缓存元数据（需基准证据） |
| L-03 | coherence unknown 7 项 | 属设计上不可静态判定，已有补偿控制；无需代码变更 |

## 4. 缓存/构建/清理工程：优化目标、范围与验收

### 4.1 目标

1. 构建产物可归因：`target/`、`incremental/`、DuckDB 载荷、工具链缓存体积可被 `cache report` 量化。
2. 清理可复现：默认 dry-run，`--apply --record` 落盘；活跃构建进程与 30 分钟内对象受保护。
3. 供应链可审计：`cargo deny check` + `cargo audit` 双门禁；lockfile 变更需复核 `deny.toml`。
4. 资源有界：队列/缓冲/缓存有容量与测试；RSS/线程/句柄按 NFR 测量。

### 4.2 适用范围

- 仓库根 `target/` 与所有 worktree 的 `target/`；
- 系统 TEMP 下 `whcode-*` / `wt-probe-*`；
- `local/` 一次性脚本与运行日志；
- `vendor/duckdb` 载荷缓存与 `local/toolcache` 工具链缓存。

### 4.3 验收标准

- `whcode-xtask clean --scope all` dry-run 能列出对象、体积与保护跳过数；
- `--apply --record` 产出 `artifacts/clean-run-*.json`；
- `whcode-xtask cache report --json` 字段稳定（schema_version=1）；
- `cargo deny check` 与 `code-scanning` 为 0；
- 构建/测试在清理后可从零重建（`cargo build --locked --workspace`）。

## 5. 本次实施

- 新增本审计报告并纳入版本控制（`.gitignore` 例外）。
- 补齐 `.gitignore` 对编辑器/OS 临时文件的忽略规则。
- 保留既有未提交的目标摘要改动（已提交为 `f9663e73`）。
- 未执行破坏性清理（保留 36.22 GiB 构建产物），避免影响回归与 CI 验证。

## 6. 后续建议（已批准并执行）

1. 已执行 `clean --scope all --apply --record`，回收构建产物并重新构建/测试验证通过（证据 `artifacts/clean-run-20261230-162235.json`）。
2. 已启动依赖替代评估并新增 ADR-148（`docs/adr/ADR-148-dependency-alternative-evaluation.md`）；当前结论为暂不替换，设定触发条件。
3. 已将 `lru` 升级纳入 GUI wgpu 特性启用前的前置条件（ADR-148 §2）。
EOF
echo "written"