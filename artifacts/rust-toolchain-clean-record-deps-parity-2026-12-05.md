# 工具链 Rust 化：clean／record-deps 迁移等价性证据（2026-12-05，G5-02／T457／FR-828／ADR-107）

本证据记录 `clean.py`（B3）与 `platform-matrix/record_deps.py`（B5）迁入 `whcode-xtask`
后的旧／新输出对照结果。两 Python 脚本已删除，`build-release.yml`／`platform-verification.yml`
对应步骤改走 Rust。

## 1. clean（`whcode-xtask clean` ↔ `clean.py`）

- **stray scope dry-run**：两版 stdout 逐行一致（对象数 9、合计 0.00 GiB、条目与字节数相同）、退出码 0。
- **all scope dry-run**：两版对象数 1747、合计 18.77 GiB、各 scope 分组与条目一致；仅 Windows 上
  Python 输出 CRLF 而 Rust 按仓库 LF 口径输出，`tr -d '\r'` 后逐字节一致。
- **record JSON**（`--scope stray --record`）：两版证据 JSON 去除运行期 `date` 字段后逐字节一致
  （schema_version／mode／scope／items／bytes_total／bytes_freed／failures／blocked 字段与顺序相同）。
- 修复的真实缺陷：`render_record` 调用以 `u64` 传 `items.len()`；`clean_module` 测试一处
  `\u{767b}` 转义缺左括号（编译错误）。
- 等价性根因：复刻 Python `fnmatch`（`*`／`?`／`[...]` 含 `!` 取反与 `a-z` 区间）、Windows
  junction／reparse 判定（`FileTypeExt`＋`MetadataExt::file_attributes`，零 unsafe）、活跃窗口
  （30 分钟）与构建进程保护（`tasklist` 检测 cargo/rustc/rustdoc/cargo-clippy）。
  **注意**：stray scope 无活跃窗口保护（与 Python `scan_stray` 同口径，仅 temp/script/cache/
  download 应用）。

## 2. record-deps（`whcode-xtask record-deps` ↔ `platform-matrix/record_deps.py`）

- **同一 CI 作业环境**（含 `DUCKDB_LIB_DIR` 导出，模拟 build-release／platform-verification 的
  windows job env）下，两版 `deps-windows.txt` 去除 `generated_at_utc` 时间戳后逐字节一致、退出码 0。
- 修复的两处真实缺陷：
  1. `find_duckdb` 的载荷偏好键误用 `rustc -vV` 的 gnullvm 编译目标（`x86_64-pc-windows-gnullvm`
     不匹配任何 vendor 载荷目录名，导致误选 aarch64）；应改用宿主架构 MSVC 载荷三元组
     `host_triple()`（AMD64→`x86_64-pc-windows-msvc`），与 Python `find_duckdb` 内部自算
     `host_triple()` 同口径。`[platform] host_triple` 字段仍记真实编译目标（gnullvm）。
  2. `merge_block` 逐行过滤丢弃了 `cargo tree` 输出内部的空行（cargo tree 在工作区成员子树间
     插入空行，共 17 行）；应保留块内空行、仅剥离 stdout／stderr 各自首尾，与 Python
     `"\n".join(p for p in (stdout.strip(), stderr.strip()) if p)` 同口径。
- 零 unsafe：内存探测用 PowerShell `Get-CimInstance`（Python 用 ctypes 调 `GlobalMemoryStatusEx`），
  语义等价；OS 五元组用 `std::env::consts`＋PowerShell 重建 Python `platform` 模块推导口径。

## 3. 门禁与测试

- `cargo test -p whcode-dev`：xtask 二进制 100、`clean_module` 18、`record_deps_module` 24、
  `cross_check_module` 14、`setup_windows_llvm_module` 18 全绿。
- `cargo clippy -p whcode-dev --all-targets -- -D warnings` 零告警；`cargo fmt --all --check` 通过。
- `python-inventory`：跟踪 22 个、台账 22 个一致（删除 `clean.py`、`record_deps.py` 后）。
- `toolchain-no-python`：3 个工作流登记为迁移缺口，无未登记执行（build-release／
  platform-verification 因 package-windows／setup-windows-llvm／benchmarks／GUI 探针仍调 Python
  而保留登记）。
- `workflows`：工作流语义门禁通过。
- `eol`：CRLF 0、BOM 0；`docs-style`：无违规；`layout`：6 项通过。

## 4. 边界与未取得

- Check 529 保持 `missing`：CI 仍安装 Python，其余 13 个脚本（benchmarks 6、
  package-windows、make-brand-assets、subset-fonts、setup-windows-llvm、smoke-sensenova，以及
  登记缺口的 web-ui-check／gui-probe）未迁。
- `web-ui-check.py`（Playwright＋Chromium）与 `gui-probe.py`（OS 级按键注入）依 rust-toolchain-policy.md
  §5 登记为缺口：Rust 侧无等价的轻量浏览器／OS 自动化库，退出条件为出现经安全审计的轻量依赖或该验收
  改为 JS 原生测试面。
- 本地对照时 Python 直接运行未见 `DUCKDB_LIB_DIR`（`<未设置>`）而 Rust 经 `cargo run` 注入见其值；
  该差异属调用方式而非工具逻辑——CI 作业 env 已导出该变量时两版一致（见 §2）。
