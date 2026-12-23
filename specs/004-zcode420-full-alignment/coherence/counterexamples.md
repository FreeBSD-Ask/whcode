# 反例台账（M ⊭ γ）

**建立**：2026-12-22（004 立项） | **判据**：`whcode-xtask coherence --ledger-check --spec 004` | **单一事实源**：本文件

## 登记规则

1. 登记不等于通过：`status：open` 的条目仍是未满足条款，不得在验收结论里被当作已处理。
2. 每条固定六字段：`id`、`axiom`、`evidence`、`owner`、`exit`、`status`；缺一即台账自身不合法。
3. `closed` 条目必须附修复证据路径；销号不回写历史，保留原条目。
4. 当前运行出现、本台账没有的反例：`pre` 阶段判红；`mid`／`end` 记录并列入报告。
5. 反例按 `axiom` 与本次运行对账；同一公理再次失败而旧条目已 `closed`，按新反例处理。
6. 条目格式固定为 `- id：` 开头，其余字段各占一个缩进行 `  <field>：<value>`；
   `status：closed` 的值里必须出现“修复证据”四字并给出路径。

## 台账

- id：CE-001
  axiom：COH-M1-06
  evidence：2026-12-23，`cargo test -p whcode-platform --lib host::` 在干净基线（`git stash` 后 HEAD `7fb1a2d4`）同样失败：`restrict_private_file_reports_missing_path` 在 `crates/whcode-platform/src/host.rs` panic，缺失路径在 Windows 返回 `Ok`，与测试声明的“两个平台都不伪造成功”相反。根因实测：`icacls` 对缺失路径返回 exit 2（“Failed processing 0 files; Failed processing 1 files”），失败分支随后落入“非 NTFS 卷跳过”兜底并返回 `Ok`，把“对象不存在”静默当成“平台不支持 ACL”。
  owner：安全与平台工作包
  exit：`tighten_windows_acl` 在调用 `icacls` 前先判对象存在；缺失返回 `IoError` 且消息含路径；非文件／非目录同样拒绝。
  status：closed；修复证据：`crates/whcode-platform/src/host.rs`（存在性前置判定＋`metadata.is_file()/is_dir()` 校验）；`cargo test -p whcode-platform --lib` 47/47 通过（2026-12-23）

- id：CE-002
  axiom：COH-M1-01
  evidence：2026-12-23，`crates/whcode-web/frontend/projection.js` 声明 `PROJECTION_SCHEMA_VERSION = 4`，而 Rust `whcode_app::projection::PROJECTION_SCHEMA_VERSION` 已为 5（z.A.001 决策 4）。Web 客户端收到任何快照都会返回 `schema_mismatch`。既有门禁只断言“存在拒绝分支”的字符串片段，不比较数值，因此漂移未被拦截。
  owner：Web 前端工作包
  exit：常量与 Rust 逐值相等，并有门禁拦截后续漂移；快照级字段由浏览器 reducer 透传。
  status：closed；修复证据：`crates/whcode-web/frontend/projection.js`（常量改 5、`active_input_client_id`／`active_input_interrupted` 快照与增量透传、缺字段即拒）；`crates/whcode-web/src/assets.rs` 新增 `projection_schema_version_matches_rust_constant` 与 `projection_assets_carry_active_input_fields`

- id：CE-003
  axiom：COH-M1-01
  evidence：2026-12-23，新增迁移 v27（`events.client_id`）后，`whcode-cui`、`whcode-ssh`、`whcode-web` 及三个契约测试的 `include_str!` 迁移子集未同步，导致 `Binder Error: Referenced column "client_id" not found`。同类漏补历史上已发生三次（v12、v13、v26，均记录在夹具注释里）。
  owner：存储与前端工作包
  exit：夹具最高版本等于迁移目录最高版本、无跳版；引用迁移的 Rust 文件必须登记；例外须写理由。
  status：closed；修复证据：八处夹具补 v27（`crates/whcode-cui/src/lib.rs`、`crates/whcode-ssh/src/{adapter,server}.rs`、`crates/whcode-web/src/{api,broadcast}.rs`、`tests/contract/{test_json_envelope,test_tui_cui_parity,test_web_security_defaults}.rs`）；新增 `tests/contract/test_fixture_migrations.rs`

- id：CE-004
  axiom：COH-M1-01
  evidence：2026-12-23，`crates/whcode-bin/src/workspace.rs` 的备份测试把库回退到 v9 再重放迁移，新增迁移必须在撤销清单里同时撤 DDL；v27 漏撤，`opening_workspace_backs_up_before_migration_and_only_once` 因“列已存在”失败。
  owner：存储工作包
  exit：撤销清单覆盖每条新增迁移的 DDL；重放迁移通过。
  status：closed；修复证据：`crates/whcode-bin/src/workspace.rs` 撤销清单补 `ALTER TABLE events DROP COLUMN client_id`；该测试通过（2026-12-23）

- id：CE-005
  axiom：COH-A2-01
  evidence：2026-12-23，`coherence --phase end --strict --spec 004` 报“FR-203／606／611／725… 缺 Check”与“FR-101 缺任务”。三项同源缺陷：① 004 的 FR 全集取自它自己的 `spec.md`（不逐条定义 FR-7xx），源码里正常的 FR 引用被当成幻影；② FR 闭合谓词把 001 的全部 230 条要求 004 账本，而 004 按 plan.md 只承接一小部分；③ `find_fr_composites` 只认 ASCII `/`，中文正文用全角 `／`，`FR-606／203／729／845` 的后三项从未被识别；④ `checklist.md` 的 40 条 ZC 只写“来源：Task ZA-nnn”，未列出对应 FR。
  owner：门禁与账本工作包
  exit：`ledger.toml` 声明 `fr_source` 与 `fr_scope`；并列解析接受全角分隔符并有单测；40 条 ZC 逐条列出对应 FR；004 `end --strict` 零反例且 001 三门禁输出不变。
  status：closed；修复证据：`crates/whcode-dev/src/bin/xtask/ledger.rs`（`fr_source`／`fr_scope`／`fr_spec()`／`parse_fr_scope`）、`coherence.rs`（`scan_fr_line` 单趟状态机替代旧双函数、`fr_scope()` 过滤、`fr_hits_expands_composites_and_ranges` 与 `spec_fr_ids_reads_definitions_only` 单测）、`counts.rs`（改用 `fr_spec()`）、`specs/004-zcode420-full-alignment/ledger.toml`（声明两键）、`checklist.md`（40 条 ZC 补 FR）；004 `coherence --phase end --strict --spec 004` = counterexample=0（2026-12-23）

