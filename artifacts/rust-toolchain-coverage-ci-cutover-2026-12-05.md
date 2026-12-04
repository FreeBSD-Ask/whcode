# 工具链去 Python：覆盖率门禁 CI 收口（2026-12-05，G5-02／T457／FR-828／ADR-107）

## 范围

将 `.github/scripts/check-coverage.py` 的 CI 调用收口到已存在的 Rust 等价版
`whcode-xtask coverage`（2026-12-01 迁，commit `5f302ca`），删除脚本，移出迁移白名单。

## 改动

- `.github/workflows/platform-verification.yml`：覆盖率步骤由
  `python .github/scripts/check-coverage.py --json …` 改为
  `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- coverage --json artifacts/coverage.json`。
- `crates/whcode-dev/src/bin/xtask.rs`：从 `PYTHON_ALLOWLIST` 移除 `check-coverage.py`。
- 删除 `.github/scripts/check-coverage.py`。
- `AGENTS.md` §3：覆盖率命令改走 `whcode-xtask coverage`。
- 文档：`docs/guides/rust-toolchain-policy.md`（B2 迁移表、§4.1 进度、§4 概述）、
  `specs/001-whcode-harness/tasks.md` T457 第七批、`CHANGELOG.md`。

## 等价性

Rust 版判定口径与 Python 版一致：crate 级行覆盖（`lines.count`／`covered` 汇总）、
阈值 90.0%、同 `whcode-app`／`whcode-store` 两 crate、工具缺失或 JSON 无法解析一律失败。
本批只换解释器，不改判定逻辑，故数字口径不变。

实跑（本机，净树）：

```
cargo run … whcode-xtask coverage
  OK   whcode-app: 21386/23724 行 = 90.15%
  FAIL whcode-store: 11520/12901 行 = 89.30%
FAIL: whcode-store 行覆盖 89.30% < 90.0%   (exit 1)
```

`store 89.30%` 为既有覆盖率现状（与 Python 版同判，CHANGELOG 记录 store 曾 89.72%／90.02%
波动），非本次迁移引入。`coverage-pilot` job 仅 `schedule`／`workflow_dispatch` 运行、
非 required check，此 FAIL 不阻断推送；本批不改阈值、不加豁免（遵守 Check 368／448 口径）。

## 门禁结果

| 门禁 | 结果 |
|---|---|
| `python-inventory` | 跟踪 20 个、台账 20/20 一致，无新增脚本 |
| `toolchain-no-python` | 3 个工作流登记为迁移缺口，无未登记 Python 执行 |
| `workflows` | 工作流语义门禁通过 |
| `coverage`（实跑） | app 90.15% OK；store 89.30% FAIL（既有现状，非阻断） |

## 未取得（如实登记）

- CI 未实际运行（无远端仓库可推送），覆盖率步骤的真实 CI 数字未取得；
  Check 529 保持 `missing`。
- 其余 14 个 Python 脚本未迁，`platform-verification.yml` 仍因 benchmarks／测量脚本
  保持 `toolchain-no-python` 登记。
