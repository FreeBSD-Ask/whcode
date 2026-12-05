# 源码零上游产品名字面量（G5-06）证据

- **日期**：2026-12-05
- **范围**：`crates/**/*.rs`、`tests/**/*.rs` 及各自 `Cargo.toml`（任务书 v5 §G5、
  T457／FR-828；2026-12-03 用户指令升为可执行批次）。
- **契约**：`tests/contract/test_source_no_legacy_brand.rs`
  （`cargo test -p whcode-tests --test source_no_legacy_brand`，3/3 通过）。
- **文件更名**：`test_zcode4_parity.rs → test_whcode4_parity.rs`（目标
  `zcode4_parity → whcode4_parity`）、`test_zcode4_layout.rs → test_whcode4_layout.rs`
  （目标 `zcode4_layout → whcode4_layout`）。

## 扫描结果

命令：`rg -ni "zcode" crates tests --glob '*.rs'`

替换后仅剩 3 行，全部为契约登记的功能性豁免（不是品牌残留）：

| 位置 | 行内容 | 豁免理由 |
|---|---|---|
| `crates/whcode-domain/src/i18n.rs:709` | `const LEGACY_DIR: &str = ".zcode/";` | 旧工作区目录禁令常量：迁移期识别并拒绝旧目录残留配置，改名会改变行为 |
| `crates/whcode-dev/src/bin/xtask/clean.rs:99` | `"zcode-src",` | 外部参考源码克隆目录名，清理永久豁免项（真实目录 `local/zcode-src` 存在） |
| `tests/contract/test_whcode4_parity.rs:34` | `docs/matrices/zcode4-ui-parity.md` | 基线矩阵文档产物路径；`docs/` 不在源码更名范围 |

其余命中（86 处）按原大小写改为 `whcode`，或对“上游基线”语义处改为中性表述
（`retry.rs` 的对照说明、`theme_tokens.rs` 的外部源码克隆引用）。注释中的变更不改变行为，
`cargo clippy --workspace --all-targets -D warnings` 零告警、受影响 crate 测试全绿。

## 未取得

- CI 实跑结论（`platform-verification` 等）待推送后回填，不以本机结果冒充（ADR-037）。
- `rg -ni "zcode" crates tests` 尚余上表 3 行豁免，因此**不声明“全仓零命中”**；契约按行
  豁免并要求理由，新增未登记即失败。