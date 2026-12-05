# 工具链去 Python：EOL 门禁收口（2026-12-05，G5-02／T457／FR-828／ADR-107）

## 范围

`check-eol.py` 的 Rust 等价版 `whcode-xtask -- eol` 早已迁（policy 记录等价），CI 步骤
（`platform-verification.yml` 多处）亦已走 Rust，Python 脚本已无 CI 调用。本批补收口：
移出 `PYTHON_ALLOWLIST`、删除脚本、改 CONTRIBUTING.md 命令。

## 改动

- 删除 `.github/scripts/check-eol.py`。
- `crates/whcode-dev/src/bin/xtask.rs`：从 `PYTHON_ALLOWLIST` 移除 `check-eol.py`。
- `CONTRIBUTING.md`：EOL 自查命令由 `python .github/scripts/check-eol.py` 改为
  `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- eol`。
- 文档：`docs/guides/rust-toolchain-policy.md`（B2 迁移表、§4 概述、§4 进度表）、
  `specs/001-whcode-harness/tasks.md` T457 第八批、`CHANGELOG.md`。

## 等价性

Rust 版判定口径与 Python 版本一致：跟踪文本文件、跳过二进制、CRLF／BOM 违规计数。
CI 早已切 Rust，本批无判定改动，仅删除无调用方的遗留脚本。

实跑（本机，净树）：

```
cargo run … whcode-xtask -- eol
  跟踪文件总数：1112（跳过二进制 132）
  CRLF 违规：0
  BOM 违规：0   (exit 0)
```

## 门禁结果

| 门禁 | 结果 |
|---|---|
| `python-inventory` | 跟踪 19 个、台账 19/19 一致，无新增脚本 |
| `toolchain-no-python` | 3 个工作流登记为迁移缺口，无未登记 Python 执行 |
| `workflows` | 工作流语义门禁通过 |
| `eol`（实跑） | CRLF 0、BOM 0 |

## 未取得（如实登记）

- CI 未实际运行（无远端仓库可推送），Check 529 保持 `missing`。
- 其余 13 个 Python 脚本未迁，`platform-verification.yml` 仍因 benchmarks／测量脚本
  保持 `toolchain-no-python` 登记。
