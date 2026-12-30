# 标准基线（单一事实源）

**建立**：2026-11-14（ADR-072；研读证据 `research/standards-alignment/`） | **强制级**：本文件是“本仓承认哪些标准、什么版本、作何判定”的唯一出处；其他文档引用标准时链接到这里，不各自登记版本

**口径**：

1. 版本事实以标准组织官方页为准（ISO.org／IEEE SA／Open Group／NIST／openstd.samr.gov.cn），每年至少复核一次；上游换版即复审对应行。
2. 本仓不宣称任何合规或认证；安全关键类（IEC 61508、ISO 26262、DO-178C／DO-330、ISO/SAE 21434）只作思想参照，不对标。
3. 判定五类：已覆盖／部分覆盖／缺口／有意偏离／不适用；逐域细节见 `research/standards-alignment/matrix.md`（研究证据，不承载承诺）。
4. 门禁：`cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- standards-baseline`（结构检查：本文件登记行六字段齐全、判定取值合法、停用登记节在场；`--strict` 另查已停用标准裸引用，SDK 批次落账后评估接入 CI）。

## 基线登记

| 编号／名称 | 现行版本（2026-11-14 核验；2026-12-29 全表复核） | 状态 | 本仓判定 | 本地映射锚点 | 复审触发（绑定命令或事件） |
|---|---|---|---|---|---|
| ISO/IEC/IEEE 12207 | **2026**（第 2 版，2026-04-29；2017 版同日撤销） | 现行 | 已覆盖（G0—G5 全链） | `software-engineering-process.md` §2—§7 | 本行版本年变化；GB/T 8566 国标跟进新版 |
| ISO/IEC/IEEE 15288 | 2023 | 现行 | 不适用（体系参照，主对标 12207） | —— | 12207 行复审时连带 |
| GB/T 8566-2022 | 2022（IDT 12207:2017——该版已撤销，见下节；2023-05-01 实施） | 现行 | 不适用（经由 12207 覆盖） | —— | 同 12207 行 |
| ISO/IEC 33002／33004（过程评估） | 2015 | 现行 | 不适用（单人项目不评级；取“评估可重复”精神） | philosophy §6 | 无（评级前提＝多角色组织） |
| ISO/IEC/IEEE 29148 | 2018 | 现行 | 已覆盖 | `requirements-engineering.md` | 新版发布即复审；G1 门禁红 |
| GB/T 9385-2008 | 2008 | 现行 | 不适用（国际现行版已对标） | —— | 无 |
| IEEE 1012 | **2024**（系统软件硬件 V&V） | 现行 | 已覆盖（思想：任务挂过程、分级裁剪）＋有意偏离（无独立 V&V 组织） | G3／G4；resource-budget 任务级铁律；ADR-037 | 新版发布；ADR-037 修订 |
| ISO/IEC/IEEE 29119 系列 | -1:2022／-2:-3:2021／-4:2021 | 现行 | 部分覆盖（无独立测试计划文档——仓库自登记） | checklist＋tests/README＋artifacts | M1 测试计划立项时复审 |
| GB/T 15532-2008／GB/T 9386-2008 | 2008 | 现行 | 不适用（同上国标口径较旧） | —— | 无 |
| ISO/IEC 25010 | **2023**（产品质量模型 **9 特性**：新增 Safety；usability→interaction capability、portability→flexibility） | 现行 | 部分覆盖（逐特性映射表见 process §5） | spec NFR；process §5 | 25010 换版；NFR 预算修订 |
| ISO/IEC/IEEE 15026-2 | 2022（保障案 claim→argument→evidence） | 现行 | 已覆盖（思想；Check→判据→证据态即分布式保障案） | evidence-states.md | 七值枚举与 check_counts 分叉时 |
| ISO 31000 | 2018（2023 年复审确认） | 现行 | 缺口（轻）——风险以 ADR 复审触发＋已知缺口表＋威胁模型承载为当前和解（ADR-072） | process §9；NFR-219 | 出现跨批次重复风险事件时升级为登记册 |
| IEEE 828 | 2012 | **停用**（Inactive-Reserved；CM 并入 12207:2017） | 停用引用锚点→12207 CM 过程＋ISO 10007:2017 | process §7 | 无 |
| ISO 10007 | 2017（新版 WD 在研） | 现行 | 部分覆盖（CM 四要素齐备、无成文 CM 计划——仓库自登记） | git＋ADR＋CHANGELOG＋traceability | 多人／多线并行常态化时复审 |
| ISO/IEC/IEEE 15939 | 2017（新版 DIS 在研） | 现行 | 已覆盖（思想：指标→测量→分位数→门禁判定） | NFR-201—210；docs/guides/resource-budget.md；artifacts/baseline.json | 测量口径变更 |
| ISO/IEC/IEEE 14764 | **2022**（无“2012 版”） | 现行 | 已覆盖（实质：维护四类均有落点，未按类标注） | CHANGELOG 分类 | 无 |
| ISO/IEC/IEEE 42010 | 2022 | 现行 | 已覆盖（实质：plan 约束＝关注点、module-design＝视图集、ADR＝AD 实践） | plan C-01—C-08；module-design；ADR | 架构描述格式争议时 |
| IEEE 1016 | 2009 | **停用**（Inactive-Reserved） | 停用引用锚点→42010:2022 | process 规范依据（已加注） | 无 |
| ISO/IEC/IEEE 26514 | 2022（2651x 系列现行） | 现行 | 已覆盖（形式更强：check-docs-style 程序化）＋26513 同题（文档可执行验收） | `whcode-xtask docs-style`；docs/guides/tui-manual-smoke.md | 风格词表变更 |
| ISO/IEC/IEEE 15289 | 2019 | 现行 | 已覆盖（等效物：contracts／spec 模板） | contracts/ | 无 |
| GB/T 8567-2006 | 2006 | 现行 | 不适用（瀑布模板体系，仅中文术语参照） | —— | 无 |
| GB/T 1.1-2020 | 2020 | 现行 | 已覆盖（同源思想：文件自反、条款可判定） | NFR-222；ADR-046 复审触发口径 | 无 |
| ISO/IEC 25051（RUSP） | 2014（第 2 版，2014-02；ISO 官网现行，取代 2006 版） | 现行 | 有意偏离（0.1.0 已发布、当前 0.1.1；G5 发布时再评估） | —— | tag 正式发布时 |
| Rust FLS | rust-lang 项目持有（2025-03 捐入，公开仓库） | 活跃 | 不适用（reference 性质；语义仲裁参照） | —— | Rust 工具链升级复审（ADR-069 口径） |
| RFC 9110（HTTP 语义；方法幂等性 §9.2.2） | 2022-06（废止并取代 7231） | 现行 | 部分覆盖（思想：POST 非幂等，副作用去重须显式键＋记录——ADR-079 决策 2） | `whcode-llm::http::webhook` | HTTP 语义换版或 webhook 接收方要求其他幂等头 |
| IETF draft-ietf-httpapi-idempotency-key-header | 草案（非标准） | 草案 | 部分覆盖（仅取 `Idempotency-Key` 头命名；不声称符合草案） | `http::webhook` 请求头 | 草案转正或弃案 |
| Agent Client Protocol（ACP，Zed 主理的社区规范） | v1（agentclientprotocol.com，2026-11-16 取读） | 活跃 | 部分覆盖（Agent 侧 automation-only：initialize／session 协商／prompt turn／tool_call 通知／取消；session/load／fs／terminal／elicitation／MCP 能力不实现并显式登记） | `crates/whcode-bin/src/acp.rs`＋`contracts/acp.md` | 上游发布 v2 或改版 v1 语义（以官方 schema release 为准） |
| OAuth 2.1 与 MCP Authorization（RFC 6749、RFC 7636、RFC 7591、RFC 8252、RFC 8414、RFC 8707、RFC 9728；MCP Authorization 2025-11-25） | MCP Authorization 2025-11-25（官方站，2026-12-28 核验）；相关 RFC 现行 | 现行 | 部分覆盖（MCP HTTP/SSE 的 PKCE S256、PRM／AS 元数据、resource 指示、令牌脱敏与有界缓存；OAuth 授权码与机器凭据流程按 ADR-145 实施） | `crates/whcode-mcp/src/oauth.rs`；`docs/adr/ADR-145-mcp-oauth-token-storage-and-catalog-cache.md` | MCP Authorization 换版；目标授权服务器要求 Client ID Metadata Document 或 client assertion；keyring 依赖变化 |
| Safety-Critical Rust Consortium guidelines | 公开仓库（2024-06 成立） | 活跃 | 已覆盖（路线不同：工具强制 vs 条款清单）〔未逐条读〕 | workspace lints＋NFR-215 | 抽读一次后更新本行 |
| MISRA Rust | **不存在** | 负向事实 | 不适用（登记防讹传；MISRA 仅有 C:2025 Addendum 6） | —— | MISRA 官方发布 Rust 准则时 |
| POSIX.1-2024（IEEE 1003.1-2024） | 2024（Open Group Issue 8，官方免费全文） | 现行 | 部分覆盖（shell 工具语义基准；ADR-070 与 ADR-115 已引用其语义域） | ADR-070；tool 文档 | shell 工具语义争议时 |
| ISO/IEC/IEEE 9945:2026（POSIX.1-2024 的 ISO 采纳） | 2026-03-24 发布（与 IEEE 1003.1-2024／Issue 8 同文本） | 现行 | 部分覆盖（语义域同 POSIX.1-2024 行，不另设映射） | ADR-070；tool 文档 | 9945 换版或 POSIX 语义争议时 |
| ISO/IEC/IEEE DIS 29148（第 3 版） | DIS（40.60 投票结束阶段，2026；未发布） | 草案 | 不适用（未发布；2018 版 2026-02-16 转 90.92“待修订”，现行判定仍按 2018 版） | `requirements-engineering.md` | DIS 转正发布即复审 |
| LSP（Language Server Protocol） | **3.18**（官方站标注 Current；3.19 Upcoming，3.17 Previous，2026-11-15 取读） | 现行 | 部分覆盖（封闭集四查询：definition／references／hover／diagnostics＋基础帧；completion 等显式不做） | ADR-078；`whcode-lsp` | 3.19 转 Current；封闭集外需求出现时 |
| SEI CERT C／MISRA C／AUTOSAR C++ | 各自现行 | 现行 | 不适用（本仓不写 C；偏离记录形态已同构于“有意偏离”） | —— | 无 |
| ISO/IEC 27001 | 2022（Annex A 93 控制项） | 现行 | 有意偏离（不做 ISMS；技术控制同构项实质覆盖） | web-deployment-security.md；logging | 安全边界扩大（公网暴露）时 |
| NIST SSDF（SP 800-218） | v1.1（19 实践 42 任务） | 现行 | 部分覆盖（PO／PS／PW 高覆盖；RV 组以现有承担物声明） | AGENTS §5；ADR-072 登记 | SSDF v1.2 发布 |
| SLSA | v1.0（build L0—L3） | 现行 | 有意偏离（无签名 provenance；触发条件：发布产物被外部引用时立项） | §5.1 action 铁律（依赖面） | 发布被分发／引用 |
| SPDX | **3.0.1**（2024-12-17 patch release，GitHub `spdx/spdx-spec` 标记 latest；3.1 仍为 RC1 预发布，不采用） | 现行 | 缺口（2026-12-03 用户指令采用 3.0.1；`license = "BSD-2-Clause"` 已是 SPDX 表达式，未生成 SPDX 3.0.1 SBOM／文档；实现归任务书 §9 任务 A，暂不执行） | `Cargo.toml` workspace license；任务书 §9.1 依赖与供应链面 | 上游 3.1 转正式版；发布产物对外分发；SBOM 生成落地 |
| GB/T 22239（等保） | 2019 | 现行 | 不适用（非关键信息系统运营者） | —— | 产品上线运营时 |
| ISO/IEC 5338 | 2023（AI 生命周期；集成方子集适用） | 现行 | 已覆盖（集成方视角）；缺集成方边界声明→ADR-072 登记 | 数据生命周期＝事件+脱敏+purge；持续监控＝关联+断链 | AI 集成形态变化（自训模型等） |
| ISO/IEC 42001 | 2023（AIMS，可认证） | 现行 | 不适用（不做认证；哲学 §10 主体性条款更强） | philosophy §10 | 无 |
| ISO/IEC 23894 | 2023（AI 风险） | 现行 | 已覆盖（思想） | redacted；估算标记；断链检出 | 无 |
| NIST AI RMF | 1.0（2023-01）＋GenAI Profile 600-1（2024-07） | 现行 | 已覆盖（思想：MAP/MEASURE/MANAGE/GOVERN 均有对应物） | 工具副作用声明；计量；权限分层 | Agentic AI Profile 精读后更新 |
| EU AI Act | 法规（2026-08 全面适用） | 生效中 | 不适用（本地开发工具，最小风险域） | —— | 向欧盟分发产品时 |
| GB 18030-2022 | 2022（全文强制，2023-08-01 实施） | 现行 | 有意偏离（内部存储与导出 UTF-8；面向中国发行时评估兼容层） | i18n 十六语言目录 | 中国大陆发行立项时 |
| GB/T 25000.51 | **2016**（“2019 版”为误记；国际对应 25051:2014，与 `ISO/IEC 25051（RUSP）` 行一致） | 现行 | 不适用（0.1.0 已发布、当前 0.1.2） | —— | 同 25051 行 |
| SWEBOK | V4.0（2024） | 现行 | 已覆盖（作知识域目录参照） | process 规范依据 | V4.1 发布 |
| POSIX.1-2017（IEEE 1003.1；tar/ustar 容器格式） | 2017（ISO/IEC 9945:2018 同文本） | 现行 | 部分覆盖（FreeBSD 发布包容器：VM 内 bsdtar 默认 restricted pax，POSIX 一致；不解析第三方包） | `.github/scripts/package-freebsd.sh`；ADR-083 §4／§7 | 容器格式争议或改用 pkg/ports 载体时 |
| ISO/IEC 15948（PNG） | 2004（Edition 1，2021 年确认；官方页 29581） | 现行 | 部分覆盖（只取 8 字节签名作类型嗅探；不实现编解码，不声称符合） | `crates/whcode-app/src/media.rs`；ADR-112 §2.1 | 新版发布或需要完整解码时 |
| ITU-T T.81（JPEG；ISO/IEC 10918-1 同文本） | 1992（09/92，现行；Corrigendum 1 在行） | 现行 | 部分覆盖（只取 SOI 标记 `FF D8 FF` 作类型嗅探；不实现编解码） | `crates/whcode-app/src/media.rs`；ADR-112 §2.1 | 新版或改用其他容器（如 JPEG XL）时 |
| RFC 9649（WebP 图像格式） | 2024-11（Informational；RIFF 容器＋`WEBP` FourCC） | 现行 | 部分覆盖（只取 `RIFF`＋`WEBP` 头作类型嗅探；不实现编解码） | `crates/whcode-app/src/media.rs`；ADR-112 §2.1 | RFC 换版或容器标识变化时 |
| ISO/IEC 29100（隐私框架） | 2024（2024-02-16 取代 2011 版及其 2018 修正） | 现行 | 部分覆盖（反馈包数据最小化与目的限定；无成文隐私计划） | `crates/whcode-app/src/feedback.rs`；ADR-113 §2 | 新版或反馈／遥测面扩大时 |
| The Update Framework（TUF）规范 | 1.0.37（2026-10-08） | 活跃 | 不适用（更新后端未实现；接入前为签名元数据与回滚保护的前置约束） | ADR-113 §4 | 更新后端立项或接入时 |

## 已停用与负向事实登记（防讹传引用）

| 对象 | 事实 | 处置 |
|---|---|---|
| IEEE 1016-2009 | Inactive-Reserved（停止维护） | 引用时必须加注状态；架构描述锚点改 42010:2022 |
| IEEE 730-2014 | 已撤销（2025-03-27），SQA 内容并入 12207／15288／9001 族 | 不作 SQA 锚点；QA 锚点＝12207 质量保证过程 |
| IEEE 828-2012 | Inactive-Reserved，CM 内容并入 12207:2017 | 不作 CM 锚点；CM 锚点＝12207 CM 过程＋ISO 10007:2017 |
| ISO/IEC/IEEE 12207:2017 | 已撤销（2026-04-29，由 2026 版取代） | 版本引用写 12207:2026；GB/T 8566-2022 仍 IDT 2017 内容（双轨登记） |
| “MISRA Rust” | 不存在官方文件 | 不得对标；Rust 安全编码现状见上表 Consortium 行 |
| GB/T 25000.51-2019 | 该年份版本不存在（现行 2016） | 引用写 2016 或国际 25051:2014 |

**规则**：上表对象在本仓任何文档中出现时，同段必须带停用／状态注记（`停用`、`Inactive-Reserved`、`已撤销`、`已并入` 之一）；`whcode-xtask standards-baseline --strict` 按此检查（接入 CI 的时点见 ADR-072 复审触发）。
