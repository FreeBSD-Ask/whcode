# 007 标准基线联网核验（2026-12-29）

**口径**：以标准组织官方页或官方仓库为准；每条记录“基线登记值—官方现行值—判定—来源”。
无法核验者标 `[待验证]`。

| 编号／名称 | 基线登记值 | 官方现行值（2026-12-29 取读） | 判定 | 来源 |
|---|---|---|---|---|
| ISO/IEC/IEEE 12207 | 2026（第 2 版，2026-04-29；2017 同日撤销） | 2026-04-29 发布，Edition 2，stage 60.60；2017 版 2026-04-29 撤销 | 一致 | iso.org/standard/90219.html；iso.org/standard/63712.html |
| ISO/IEC 25010 | 2023（9 特性，新增 Safety） | 2023-11-15 发布，Edition 2，9 特性 | 一致 | iso.org/standard/25010 |
| ISO/IEC/IEEE 29148 | 2018 现行；DIS 第 3 版 40.60 投票结束 | 2018 版 stage 90.92“to be revised”（2026-02-16）；DIS 第 3 版 stage 40.60（2026-12-08 投票结束），101 页 | 一致 | iso.org/standard/72089.html；iso.org/standard/94091.html |
| ISO/IEC/IEEE 42010 | 2022 | 2022-11-07 发布，Edition 2 | 一致 | iso.org/standard/74393.html |
| ISO/IEC/IEEE 9945 | 2026-03-24 发布 | 2026-03-18 发布，Edition 2，Issue 8 | 一致（日期以官方页 60.60 为准） | iso.org/standard/91911.html |
| DuckDB 引擎 | 2.0.1（MIT） | v2.0.1 于 2026-11-20 发布（LTS 首个补丁版）；许可 MIT，Copyright 2018-2026 Stichting DuckDB Foundation | 一致；许可声明未随包（F-005） | github.com/duckdb/duckdb/releases/tag/v2.0.1；duckdb.org/2026/11/20/announcing-duckdb-201 |
| Rust 工具链 | 1.101.0（2026-12-24 发布） | 2026-12-24 发布 1.101.0 | 一致 | blog.rust-lang.org/2026/12/24/Rust-1.101.0/ |
| LSP | 3.18 Current；3.19 Upcoming | 官方页“latest version is 3.18”（3.18.0 2026-04-06）；3.19 文档标注 Upcoming | 一致 | microsoft.github.io/language-server-protocol/ |
| MCP Authorization | 2025-11-25 | 规范修订 2025-11-25（含 OAuth 2.1 草案、RFC 8414／7591／9728、Client ID Metadata Documents） | 一致 | modelcontextprotocol.io/specification/2025-11-25/basic/authorization |
| SPDX | 3.0.1（3.1 RC1 预发布） | 3.0.1 为当前稳定 patch；3.1-RC1 为 Pre-release | 一致 | github.com/spdx/spdx-spec/releases |

## 结论

- 10 组核验与基线登记一致；无版本误判或停用登记错误。
- 发现 1 处文档层面问题：基线表头“现行版本（2026-11-14 核验）”滞后于表内 2026-12-28 核验行（F-012）。
- DuckDB 许可为 MIT，基线仅在 ADR-DB-BUILD 注明“MIT 许可”，但发布包未随附许可原文（F-005）。
- 无法核验项：无（全部为官方页取读）。
