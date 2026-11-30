# ZCode 4.0 × WHCode 对齐研究（research/zcode4-comparison/）

> **状态：现行（2026-11-30 建立）。** 本目录以 ZCode `v4.0.0` 为一手基线，
> 替代 `research/zcode-comparison/` 的 v3.18.2 快照用于 4.0 对齐判定。
> 旧目录继续作为历史参照；两者冲突时，本目录优先，且以 `local/zcode-src` 当前
> `HEAD` 的可复现事实为准。

## 1. 基线

| 项 | 取值 | 证据 |
|---|---|---|
| ZCode 版本 | `4.0.0` | `local/zcode-src/package.json` |
| ZCode commit | `a4b4445141eb7d3b3e99eada9292775383bfc44e`（2026-11-23） | `git -C local/zcode-src log -1` |
| ZCode 标签 | `v4.0.0` | `git -C local/zcode-src tag --list v4.0.0` |
| 上游仓库 | <https://github.com/zai-org/ZCode> | `git remote -v` |
| 复刻方法论参照 | `storytold/craft-anything` commit `800b447e6cc49ffab6b91ff9f506a448f9ffdb5f`（2026-11-30） | `local/craft-anything` |
| WHCode 账本基线 | FR-808、T437、Check 509（2026-11-30 门禁实测） | `check_counts.py`、`traceability.py` |

ZCode 源码克隆在 `local/zcode-src`，**不入库**；本目录只登记路径与 commit，
引用时以仓库内相对路径定位（省略 `local/zcode-src/` 前缀）。上游可能继续演进，
实施前必须重读对应文件；快照过期即触发复审。

## 2. 用途与边界

本目录回答三个问题：

1. ZCode 4.0 的用户可见功能与 UI 面有哪些？证据在哪个文件？
2. WHCode 当前做到哪一步？哪些已对齐、哪些缺失、哪些属于有意差异？
3. 按 craft-anything 的净室复刻方法，下一步怎么研究、构建、比对与收敛？

本目录是**研究证据，不是需求承诺**（ADR-045）。任何一项落地必须先走 G0—G5：
ADR 与 FR／任务／Check 在主账本登记后才改代码。研究结论不得直接当作验收通过。

## 3. 文件索引

| 文件 | 内容 |
|---|---|
| [methodology.md](methodology.md) | craft-anything 复刻方法论提取、十条可执行规则、与 WHCode 门禁的映射 |
| [inventory.md](inventory.md) | 16 域功能清单：ZCode 4.0 证据、WHCode 现状、处置（对齐／新增／重写／有意差异） |
| [ui-parity.md](ui-parity.md) | UI 表面清单：工作区、对话、任务侧栏、设置、预览、终端、分享与移动远控 |
| `../zcode-comparison/` | 2026-10-28 成文的 v3.18.2 历史快照（superseded） |

## 4. 0 信任与三次复查

- **查证**：结论回到 `local/zcode-src` 源码与 `docs/**` 原文；不以旧报告转述为证据。
- **交叉验证**：每个域至少用两条独立线索（例如 UI 消费侧与协议 schema、文档与代码入口）。
- **判定**：能复现的写“已核验”；无法在克隆内确认的标 `[待验证]`；冲突写“存疑”并给出复现命令。
- 本目录不声称 WHCode 已实现某能力；实现状态以 `specs/001-whcode-harness/tasks.md` 与
  `checklist.md` 为准，登记表以 `whcode-app::surface::SURFACES` 为准。

## 5. 与既有研究的关系

- `research/zcode-comparison/`：v3.18.2（commit `fec9759`）的 16 域深度报告，
  其“WHCode 现状”列已多次失效，只作 ZCode 侧历史证据。
- `research/dsh-comparison/`：另一款 harness 的对照，2026-11-20 复核结论仍是
  WHCode 现状判定的一部分；本目录不重复其判定。
- 本目录新增的是 **4.0 增量与 UI 面**：V4 会话投影、聊天布局对等、composer 能力表、
  多会话分屏、命令面板、任务侧栏权威、Goal 命令、动态工作流、插件市场、移动远控等。

## 6. 复审触发

1. `local/zcode-src` 的 `HEAD` 不等于 `a4b44451`，或出现 `v4.1` 及以上标签 ⇒ 复审本目录。
2. 上游 `docs/v4-refactor/**`、`docs/ui/**`、`docs/chat/**` 发生重命名或删除 ⇒ 先修证据路径再判定。
3. WHCode 对等矩阵出现未登记差距，或本目录“现状”列与 `tasks.md` 冲突 ⇒ 以可复现事实为准并同步。
