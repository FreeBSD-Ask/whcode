# docs/matrices

平台、三端能力与运行时矩阵（tasks.md T007、T028、T087、T118、T120）。

矩阵文档状态：

| 文件 | 内容 | 交付任务 | 状态 |
|---|---|---|---|
| `platform-matrix.md` | 各平台精确版本、架构、角色、构建与运行验证状态；性能预算冻结状态 | T028（M0） | 已产出（2026-12-26 更新：ADR-141 gnullvm 原生宿主；性能预算见 ADR-025 冻结记录） |
| `decisions.md` | D-01—D-13 决策点、结果、证据引用与责任人 | T030（M0 起持续更新） | 已产出 |
| `feature-parity.md` | 三端（TUI/CUI/Web）+ SSH 的业务能力矩阵与权限一致性 | T087（M5） | 已产出（受校验产物，单一事实源 `whcode-app::surface::SURFACES`） |
| `runtime-inventory.md` | 运行时能力等级（Full/Restricted/ShellOnly）、payload 哈希与许可证清单 | T120（M9 前） | 已产出（2026-12-29 复核：runtime 命令面已退役） |
| `compatibility.md` | Windows 11 amd64 兼容矩阵与已知限制（随发布包分发） | T118 | 已产出（2026-12-29 复核） |
| `ui-difference-licenses.md` | ZCode 4.2.0 对齐有意差异与许可证 | 004（ADR-105） | 已产出 |
| `zcode4-ui-parity.md` | ZCode 4.2.0 UI 对等矩阵（由 `ui-surface-registry.toml` 生成） | 004 | 已产出（受校验产物） |
| `ui-surface-registry.toml` | UI 面登记表单一事实源（149 面） | 004 | 已产出 |
| `perf-baseline-pr.json` | PR 基准回归基线 | T311—T314 | 已产出 |

相关 ADR：`docs/adr/ADR-DB-BUILD.md`（DuckDB 预编译库）、`docs/adr/ADR-011-platform-commitment-revision.md`
（OpenBSD/DragonFly 改为经内置 SSH 客户端控制）。

纪律：

- 平台承诺必须写明精确 OS 版本与 CPU 架构，不以“Windows”“BSD”作无限范围承诺（§9.1）；
- 未经实测的能力不得出现在矩阵中标记为“已交付”（宪法原则 VII）；
- 平台/运行时限制必须可查询（NFR-107），并随依赖升级更新（§15 PR 清单）。
