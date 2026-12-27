# 生产区 panic 允许清单（SA-008，2026-12-27）

**口径**：统计来自 `specs/006-whcode-full-self-audit/inventory/file-ledger.tsv` 的
`prod_expect`／`prod_unwrap`／`prod_panic`／`prod_eprint`（生产区＝文件首个 `#[cfg(test)]` 之前）。
**规则**：新增生产区 `expect`／`unwrap`／`panic!` 须在本表登记（文件、不变式、理由、复审触发）；
未登记即视为缺陷，评审可拒。测试代码不适用本表（测试用 `expect` 允许）。

## 1. 库层生产区站点（2026-12-27 快照）

| 文件 | expect | unwrap | panic | eprintln | 说明 |
|---|---|---|---|---|---|
| `crates/whcode-app/src/approval.rs` | 1 | — | — | — | 不变式断言 |
| `crates/whcode-app/src/cert.rs` | 4 | — | — | — | `#[expect]` 标注的证书装配不变式 |
| `crates/whcode-app/src/compaction.rs` | 1 | — | — | — | 不变式断言 |
| `crates/whcode-app/src/findings.rs` | 1 | — | — | — | 不变式断言 |
| `crates/whcode-app/src/runtime_mgmt.rs` | 1 | — | — | — | 不变式断言 |
| `crates/whcode-app/src/turn.rs` | 7 | — | — | 3 | 状态机不变式；3 处降级诊断 |
| `crates/whcode-app/src/goal_verification.rs` | — | — | — | 1 | 降级诊断 |
| `crates/whcode-app/src/hooks.rs` | — | — | — | 1 | 降级诊断 |
| `crates/whcode-app/src/prompt_snapshot.rs` | — | — | — | 3 | 降级诊断 |
| `crates/whcode-app/src/steer.rs` | — | — | — | 1 | 锁中毒降级诊断 |
| `crates/whcode-cui/src/cli.rs` | 1 | — | — | — | 参数解析不变式 |
| `crates/whcode-llm/src/http/client.rs` | 2 | — | — | — | `#[expect]` 标注的 TLS 装配不变式 |
| `crates/whcode-llm/src/http/option_map.rs` | 7 | — | — | — | 解析器不变式（“至少含 EOF”等） |
| `crates/whcode-llm/src/http/protocols.rs` | 2 | — | — | — | 协议不变式 |
| `crates/whcode-llm/src/retry.rs` | 2 | — | — | — | 状态不变式（“已存错误”） |
| `crates/whcode-lsp/src/client.rs` | — | — | — | 1 | 进程树回收失败诊断 |
| `crates/whcode-mcp/src/bin/http-test-server.rs` | 2 | — | — | — | 测试服务器入口（非库） |
| `crates/whcode-platform/src/host.rs` | — | — | — | 1 | 卷 ACL 不支持诊断 |
| `crates/whcode-ssh/src/proto.rs` | — | — | — | 4 | 协议降级诊断 |
| `crates/whcode-store/src/export.rs` | 1 | — | — | — | 表名序列化不变式 |
| `crates/whcode-store/src/goal.rs` | 1 | — | — | — | 不变式断言 |
| `crates/whcode-store/src/test_util.rs` | 2 | — | 1 | — | 测试支持模块（非生产路径） |
| `crates/whcode-tui/src/rowbackend.rs` | 2 | — | — | — | 行内分段不变式（“行内至少两段”） |
| `crates/whcode-tui/src/tests_support.rs` | 4 | — | — | — | 测试支持模块（非生产路径） |
| `crates/whcode-web/src/broadcast.rs` | — | — | — | 1 | 广播降级诊断 |
| `crates/whcode-web/src/web_css.rs` | 1 | — | — | — | 主题冻结调色板不变式 |

`whcode-dev` 与 `whcode-bin` 的 `print`／`eprint`／`expect` 属工具与装配根，不列入本表。

## 2. 复审触发

- `prod_expect`／`prod_unwrap`／`prod_panic` 任一计数增加 ⇒ 评审必须在本表登记新站点；
- 库层 `eprintln!` 迁移到统一诊断通道后，本表 `eprintln` 列清零；
- 测试支持模块（`test_util.rs`、`tests_support.rs`）若进入生产路径，按缺陷处理。

## 3. 相关

- `docs/guides/resource-budget.md` §2 静态红线（禁止以 panic 规避错误处理）；
- `docs/guides/software-engineering-process.md` G3 退出判据。
