# 006 分卷档案（17 crate／文档／CI／测试／公理／安全／资源）

**日期**：2026-12-27 | **数据源**：`inventory/file-ledger.tsv`、`architecture.toml`、门禁实跑输出
**口径**：行数为跟踪文件全部行（含内联测试与注释）；“已读”指人工核验过的文件，其余为机器解析＋定点核验。

## 1. 架构卷（17 crate）

| crate | 文件数 | 行数 | 依赖（architecture.toml） | 观察 |
|---|---|---|---|---|
| whcode-domain | 53 | 62,803 | 无 | 叶子；主题、i18n、事件、错误、tokens 集中；文件数第二多 |
| whcode-app | 70 | 52,931 | domain, store, tools, llm, runtime, speckit, mcp, platform | 依赖面最宽；`turn.rs` 6,584 行，审批与远程公开函数超限走豁免 |
| whcode-bin | 31 | 27,873 | 14 个内部 crate | 装配根；`serve.rs` 8,108、`cui_dispatch.rs` 5,400 |
| whcode-dev | 50 | 27,997 | 无 | 门禁与构建前置工具；`coherence.rs` 3,681；新增 `examples/audit_ledger.rs` |
| whcode-store | 76 | 22,985 | domain, platform | 唯一 DuckDB 链接点；SQL 细节按裁定排除，边界与测试结构合规 |
| whcode-gui | 10 | 18,677 | app, domain | `lib.rs` 17,179 行为上限 2.86 倍，豁免在案（REC-013 复审） |
| whcode-web | 23 | 15,868 | app, domain | `api.rs` 6,619 行，豁免在案；Web CSS 由 token 生成 |
| whcode-llm | 19 | 12,243 | domain | `http/protocols.rs` 2,331、`client.rs` 2,116；`#[expect]` 标注 TLS 装配 |
| whcode-tools | 17 | 9,001 | domain | 内建工具；`builtins.rs` 并行会话在改 |
| whcode-tui | 11 | 7,820 | app, domain | `lib.rs` 5,251 行（未超限） |
| whcode-mcp | 14 | 6,351 | domain, platform, runtime | 含 `http-test-server` bin |
| whcode-ssh | 8 | 6,022 | app, domain, platform | `proto.rs` 2,063；`server.rs` 有 `#[allow(dead_code)]` |
| whcode-runtime | 16 | 4,122 | domain, platform | 16 文件体量均衡 |
| whcode-platform | 12 | 3,273 | domain | 唯一 `cfg(target_os)` 位置；ACL／进程树／文件关联 |
| whcode-cui | 9 | 2,910 | app, domain, speckit | `cli.rs` 有 `large_enum_variant` allow |
| whcode-speckit | 9 | 1,995 | domain | SDD 产物校验 |
| whcode-lsp | 5 | 1,902 | domain, runtime | 四查询客户端 + 模型工具面 |

结论：依赖方向与 `architecture.toml` 双向对账通过（`arch-check` 绿）；无反向边；`requires` 与
`Cargo.toml` 一致。风险集中在单文件规模（F-003）与公开 API 文档无门禁（F-004）。
豁免 6 条均带 reason 与 review（REC-013／010／002／009 触发），非永久权利，符合“豁免不是权利”的口径。

## 2. 文档卷

- 456 篇：`doc:adr` 144、`doc:guide` 40、`doc:analysis` 10、`doc:matrix` 10、`doc:other` 36、
  `spec:*` 59、`research` 64、`doctrine` 19、`evidence`（artifacts）341 中的 md、根 17。
- 链接扫描：相对链接失效 9 条，全部在 `artifacts/progress-review-2026-10-23.md`（`file:///d:/` 绝对路径）。
- ADR 编号 001—143 连续，无缺号、无重复；`adr-limits` 81 新合规、63 存量豁免（F-007）。
- 标准基线 8 组联网核验一致，2 条可补行（F-014）。
- 计数一致性：17 crate、schema v53、六套主题、16 套语言、45 条公理（目录）／54 条 `COH-` 与实际一致。
- 矛盾：`CHANGELOG.md` 头部版本约定与 `[0.1.0]` 正式发布节（F-011）；`project-status.md` 过期快照（F-012）。

## 3. CI 与发布卷

- 工作流 7 个（2944 行）：platform-verification 2,053 行为单体（F-015）；其余 6 个均 < 450 行。
- action 引用全部固定 40 位 SHA ＋ 版本注释；`action-versions.json` 复核日 2026-12-26；`check-actions` 绿。
- 工作流语义：顶层 permissions 齐备、job 级 if 不用 matrix（`workflows` 绿）。
- 无仓库内 Python 脚本（`python-inventory` 0）；BSD 通道安装并调用系统 python3（F-015）。
- 发布：`build-release` 三 job；`rust-toolchain.toml` 1.101.0；release 主程序 28.33 MiB ≤ 40 MiB。

## 4. 测试与证据卷

- 测试属性 2484 个，与 `test` 通过数一致；ignored 20 条全部带驱动方式（F-017）。
- 契约测试含：layering、layout、brand、whcode4_parity、i18n 全目录键一致、theme tokens 等。
- 账本：555 条 Check，537 非 missing；001 missing 18、004 9、005 1（F-016）。
- 覆盖率：app 90.22%、store 90.58%，余量薄（F-009）。
- 证据态：`counts` 输出 exercised 482、outcome-supported 55、missing 18；`traceability` 无断链。

## 5. 公理与融洽性卷

- 45 条目录（`axiom-system.md` §2）与 54 条可执行条目（`axioms.toml`）命名空间分离，文中显式声明。
- `coherence end --strict`：total 54、satisfied 35、registered 3（A1-05／06／07 soft）、unknown 16、unregistered 0。
- 001 反例台账 11 条：8 closed、3 open（对应 A1-05／06／07）；005 台账 0 条；004 台账 5 条。
- 字段化建议（A05／A06 的 `index=`／`scope=`）在 `axiom-system.md` §5 已给出，未落地（F-008）。

## 6. 安全与隐私卷

- `code-scanning`：0 条 open。
- 凭据扫描：`sk-`／`AKIA` 0 命中；唯一 `.pem` 为 `assets/certs/ca-bundle.pem`（CA 包）。
- 零 unsafe：`unsafe_code = "forbid"`；14 处“unsafe”命中均为标识符／字符串／测试名。
- `#[expect]` 6 处（cert.rs 4、llm/http/client.rs 2）带原因，符合“抑制必须可解释”。
- 低风险：库层 `eprintln!` 约 16 处绕过统一日志与脱敏通道（F-019）。

## 7. 资源与性能卷

- NFR 预算报告（2026-12-25 复测，工作树未提交）：四条 passed；NFR-201 余量 <3%（F-010）。
- 通道：`mpsc::channel()` 6 处为一次性 done 信号；有界 `sync_channel` 18 处。
- 生产区 `thread::spawn` 12 处（GUI 3、ssh 1、llm client 1、lsp 1、dev 工具 4、其他 2）；
  `thread::spawn` 与固定线程池（NFR-223）的复核列为后续核验点。
- `cache report`：release 1.36 GiB、主程序 28.33 MiB。
