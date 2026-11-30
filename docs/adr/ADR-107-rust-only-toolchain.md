# ADR-107：工具链全面 Rust 化与 Python 禁令

- **状态**：已批准（2026-11-30，用户指令：“工具链禁用 python，一律 rust”；在任务书 v3.1
  TB-02／TB-03 的“数据库工具链零 Python”基础上升为全仓工具链要求）
- **关联**：任务书 v3.1 TB-02／TB-03；ADR-037（CI 为验收唯一入口）；ADR-045（单一事实源）；
  ADR-082（证据节奏）；`requirements-dev.txt`；`.github/scripts/**`
- **上游依据**：craft-anything `AGENTS.md` 规则 11（应用只用 Rust，禁手写 JS／TS、
  Tauri、Electron、webview）与其 `docs/pitfalls.md` 的“工具链一致”教训；Rust 官方
  `cargo`／`xtask` 模式

## 1. 问题

任务书 v3.1 只淘汰了**数据库工具链**的 Python（DuckDB 下载、夹具、校验），
`.github/scripts/**` 仍有大量 Python 门禁：追溯、计数、文风、EOL、融洽性、清理、打包、
覆盖率、CodeQL 复核、benchmark 驱动等。用户现在要求工具链**全面**禁用 Python、一律 Rust。

风险：两套语言意味着两套错误语义、依赖安装与 CI 环境；Python 脚本无法复用 Rust 类型与
契约测试；供应链面更大；本地与 CI 行为可能漂移。

## 2. 决策

1. **语言边界**：构建、测试、门禁、诊断、清理、打包、发布、审计工具一律用 Rust 实现。
   仓库内不得有被执行（直接或间接）的 Python 代码；不得在 CI、脚本或文档命令中调用
   `python`／`python3`／`py`。
2. **执行者分类**（唯一允许的两类＋一类胶水）：
   - **Rust 工具面**：workspace 内二进制或子命令（`whcode-dev`、新增 `whcode-xtask`），
     承担门禁、生成、校验、打包、清理、证据落盘；
   - **DuckDB CLI 数据面**：建库、播种、查询校验、导入导出（版本锁 2.0.1，见 TB-01）；
   - **Shell 胶水**：只允许设置环境、调用上述两类工具、传递退出码；不得在 Shell 内解析
     数据库结果、拼接 SQL 或实现判定逻辑。
3. **迁移顺序**：
   - 第一批：门禁脚本（`traceability.py`、`check_counts.py`、`check-docs-style.py`、
     `check-eol.py`、`coherence.py`、`check-knowing-first.py`、`check-adr-limits.py`、
     `check-standard-baseline` 等）迁入 `whcode-xtask` 子命令，输出与退出码保持等价；
   - 第二批：清理／打包／发布（`clean.py`、`package-windows.py`、`record_deps.py`、
     `i18n-po.py`、`check-workflows.py`、`check-actions.py`、`check-code-scanning.py`）；
   - 第三批：基准与测量（`benchmarks/*.py`、覆盖率、资源探针）；
   - 第四批：删除 `requirements-dev.txt`、CI 的 `setup-python`／`pip` 步骤、Python 缓存键，
     并加契约测试阻止复活。
4. **等价性证据**：每个迁移必须有“旧脚本输出／退出码”与“新 Rust 子命令输出／退出码”的
   对照测试或快照；允许输出格式更稳定，但判定语义不得弱化。迁移期的 Python 文件保留只为
   对照，迁移完成后删除。
5. **单一入口**：所有门禁统一经 `cargo run -p whcode-xtask -- <gate>`（或已安装二进制）
   调用；CI 与本地命令同源。`whcode-xtask` 不链接 DuckDB（构建前置工具约束），数据库
   相关子命令调用 DuckDB CLI 或 `whcode-store` 的种子二进制。
6. **文档与示例**：命令示例、`AGENTS.md`、`CONTRIBUTING.md`、`quickstart.md` 中的
   `python` 调用全部改为 Rust 子命令；历史 ADR／CHANGELOG 的 Python 记录不改写，但需标注
   历史身份。
7. **契约门禁**：新增 Rust 契约测试扫描已跟踪文件与 CI 工作流，发现 `.py` 被执行、
   `python` 调用或 `pip install` 即失败；植入样本验证失败路径（不只验证“当前为空”）。

## 3. 后果

- **正面**：单一语言与错误信封；工具可复用 workspace 类型、配置与测试；CI 环境更小；
  本地与 CI 同源；供应链面收敛。
- **负面**：一次性迁移成本大（脚本数量多、判定细节多）；迁移期两套实现并存；Rust 编译
  时间高于脚本解释执行。承担者是工程基础设施工作包。
- **和解**：分批迁移、每批保持退出码与判定等价、用契约测试防复活；不以“重写顺手改判定”
  扩大批次。

## 4. 已知限制与失效条件

- 迁移期 Python 仍存在；在第四批完成前，“零 Python”只能是**目标态**，不得写成已实现。
- 部分脚本依赖 Python 生态的解析库（如 TOML／YAML／SARIF）；Rust 侧需选型并锁定版本，
  行为差异用对照测试收口。
- CodeQL／SonarCloud／GitHub API 的官方 CLI 或 action 不在“自研工具链”范围内；它们由
  workflow 调用，不属于仓库内 Python 代码。
- 若某门禁的 Rust 实现无法在合理成本内达到等价判定，允许延期该脚本，但必须登记缺口、
  责任人与退出条件；不得悄悄保留 Python 执行路径。

## 5. 复审触发

1. `rg -n 'python|python3|pip install' .github crates docs/guides specs/001-whcode-harness | grep -v 历史` 出现新的执行路径 ⇒ 复审迁移范围。
2. 契约测试 `toolchain_no_python` 失败 ⇒ 阻断合入，先修工具链。
3. `whcode-xtask` 子命令与旧脚本判定不一致 ⇒ 复审等价性证据，不得直接切换 CI。
4. Rust 工具引入新第三方依赖 ⇒ 按 AGENTS §4 先 ADR／依赖记录，再改 `Cargo.toml`。
