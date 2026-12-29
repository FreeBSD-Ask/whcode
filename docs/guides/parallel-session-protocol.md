# 双会话并行协作协议（共享索引）

**状态**：已批准（2026-10-29，建议书 proposal-v2 D7）| **实证**：2026-10-29 三次险情
（见 [`research/synthesis/proposal-v2.md`](../../research/synthesis/proposal-v2.md) §5）

本仓库存在**多会话共享同一工作区与 git 索引**的运行形态（`git status` 可见彼此未提交
改动、`git log` 交错）。本协议把已验证有效的做法成文化，凡并行会话一律遵守。

## 1. ADR 编号认领

- 开新 ADR **前**先 `ls docs/adr/` 核对最大编号；起草与提交**同批完成**（缩短占用窗口，
  不做占位空提交）。
- 提交前发现他人新 ADR 落地，**顺延自己的编号**并更新文中自引（2026-10-29 实例：
  工具系统 ADR 因发布线占用 047 而顺延为 048）。

## 2. 任务认领

- 批次开工前在**认知卡**（宪法原则 X，ADR-049）写明本批任务号与文件落点；
- 两个会话不认领同一批任务；跨线文件（如 `CHANGELOG.md`、`spec.md` 计数行）提交前
  先 `git log --oneline -5 -- <file>` 核对有无他人并行改动。

## 3. 提交纪律

- **pathspec 提交**：共享索引下禁止 `git add -A`/`git add .`——只暂存本批文件，
  提交前 `git status --short` 复核暂存清单里没有他人的在途改动；
- 提交信息按 Conventional Commits（AGENTS.md §9）；本机门禁全绿再提交，
  推送后跑 `whcode-xtask code-scanning` 复核（AGENTS §5.2）；
- **提交前五门禁（SA-012，2026-12-27）**：提交前必须在本机实跑并全绿——`cargo fmt --all --check`、
  `cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --locked --workspace`
  （跳过 `extreme_scale`）、`whcode-xtask docs-style`、`whcode-xtask coherence --phase end --strict`；
  任一未跑或红即不提交，避免“提交树红、工作树修”（006 自审观察到两次：004 许可证补登与
  未跟踪分析文档的直角引号，均由并行会话在提交后修复）；
- 不改动他人未提交的工作区文件（发现他人在途改动时绕行或等待，不覆盖）；
- **工作树红与提交树红分列（SB-007，2026-12-29）**：并行会话在途改动导致工作树不编译或门禁红时，
  该红只记“工作树红灯”，不得写入提交树结论；审计与验收结论绑定 HEAD 与时间戳，提交树以 CI 记录为准
  （007 自审实例：工作树因 error_banner 在途改动导致品牌契约红，HEAD `47482899` 的 CI 为绿）；
- **CHANGELOG 同批更新（SB-018，2026-12-29）**：可观察变更（功能、修复、文档事实变化）须同批更新
  `CHANGELOG.md` 的 `[Unreleased]`（SB-002 约定）；并行会话提交同样适用（007 自审实例：
  z.M.122／123／124—126／127／129 六个提交未记入，由本会话补记 `eee78e0e`）。

## 4. 产物卫生

- 构建缓存、探测脚本、对照产物一律进 `local/` 或 `CARGO_TARGET_DIR`——**仓库根只允许
  布局白名单目录**（2026-10-29 实例：杂散 `target-verify/` 目录阻断 `test_layout` 门禁）；
- 临时脚本用后由 `whcode-xtask clean --scope script` 回收，长期验证工具在脚本内 `KEEP_ALWAYS`
  显式保留。

## 5. 修订记录

- **2026-10-29（首版）**：proposal-v2 D7 批准后入库；四条规则均有当日实证。
- **2026-12-27（SA-012）**：§3 增“提交前五门禁”；依据 006 自审 `inventory/findings.tsv` F-002
  （两次提交树红→工作树修）与 SA-012 批准记录。
- **2026-12-29（SB-007）**：§3 增“工作树红与提交树红分列”；依据 007 自审 F-009（并行会话在途改动
  导致工作树不编译、品牌契约红，HEAD CI 绿）。
- **2026-12-29（SB-018）**：§3 增“CHANGELOG 同批更新”；依据 007 自审 F-023（六个并行提交未记入
  CHANGELOG，违反 SB-002 约定）。
