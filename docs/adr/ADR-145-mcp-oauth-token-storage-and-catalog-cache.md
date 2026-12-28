# ADR-145：MCP OAuth 授权、令牌存储与工具目录缓存接线

- **状态**：已批准（2026-12-28 用户 AskUserQuestion 决策：并行握手补测试收口、目录缓存装配根跨轮共享、OAuth 授权码与机器凭据、令牌存储 OS 凭据库为主且文件回退）
- **日期**：2026-12-28
- **关联**：FR-736—738／785／820／826、ADR-054（MCP 客户端最小集）、ADR-055（Streamable HTTP）、ADR-054 修订（工作区信任）、ADR-106（并发优先与有界执行器）、ADR-104（MCP 工作区信任）、ADR-123（ZCode 4.2.0 对齐基线）、NFR-101／102（平台差异与特性隔离）、NFR-213（密钥纪律）、NFR-215（零 `unsafe`）、NFR-216／217（并发档案与测量）、NFR-223（并发优先）、NFR-225（Rust-only 工具链）
- **上游依据**：MCP Authorization `2025-11-25`（modelcontextprotocol.io，2026-12-28 访问）；RFC 7636（PKCE）、RFC 8414（AS 元数据）、RFC 7591（DCR）、RFC 9728（PRM）、RFC 8707（Resource Indicators）、RFC 8252（Native App）；ZCode `4.2.0` 的 `docs/mcp-oauth-client-auth.md` 与 `docs/mcp-async-tool-catalog-cache.md`（`local/zcode-src`，只读快照 `82a618d4`）

## 1. 背景与矛盾

004 ZC-019 的三项残余：

1. z.I.037 多服务器握手：代码已在 `d2c52916` 接入 `run_bounded(io_gate())`、按配置索引重排、取消透传与失败隔离，但矩阵仍写“并行握手证据未取得”。
2. z.I.039 OAuth：安全原语已就绪（PKCE S256、PRM／AS 解析、令牌脱敏、有界 `TokenCache`），缺配置、交互授权、令牌交换与持久化。
3. z.I.041 工具目录异步缓存：`whcode_mcp::cache::ToolCatalogCache` 已有四重上限，但未接入 turn 清单；当前每步仍直接读会话快照。

矛盾：上游要求 HTTP/SSE MCP 受保护服务器可按 OAuth 2.1 授权并安全存储令牌，而本仓必须保持本地优先、默认回环、零 `unsafe`、不自动打开浏览器、不扩大凭据传播面；同时不能为短生命周期握手引入常驻线程或让缓存成为无界状态。

## 2. 决策

### D1 并行握手按现有实现收口

`McpManager::connect_workspace_with_options`（`connect_workspace_with_store_and_cancel` 保留委托）使用 `whcode_runtime::parallel::run_bounded(servers, io_gate(), …)`：在途上限取全局 I/O 闸门 4（`min(4, 服务器数)`），批次内作用域线程全部回收；结果按输入索引排序；失败逐服务器写入 `connect_errors`；turn 取消令牌透传到每服务器握手。补管理器级测试，证明 4 个各延迟 1000 ms 的本地服务器实际并行（总耗时 < 3.5 s）且全部成功，并保留既有失败隔离测试。z.I.037 矩阵锚点改为实现与测试证据，四端转已对齐。

### D2 工具目录缓存由装配根跨轮共享

`whcode-app` 的 `LlmContext.mcp_cache` 注入 `Arc<whcode_mcp::ToolCatalogCache>`（默认容量 32、单条 2 MiB、总量 16 MiB、TTL 30 分钟）：CUI 每次调用新建，TUI／GUI／Web 经装配根 `ServeLlm` 持有并跨轮复用；`McpManager` 的可选缓存入口在握手成功后写入，工具清单投影时优先读取（命中时跳过 `tools/list`）。

- 缓存键：`ToolCatalogCache::cache_key(server, negotiated_version)`，包含服务器名、命令、URL、参数、env 与 oauth 配置及协议版本；配置变化即自然 miss。
- 失效：会话失效在 `tool_manifest` 跳过并注记；配置变化经键失配；显式 `invalidate` 保留给未来 `notifications/tools/list_changed` 推送（当前 HTTP 传输不做订阅，登记为已知限制）。
- 回退：无缓存入口时行为与现版本一致；缓存 `put` 超限拒绝写入，投影回退到本会话快照。

### D3 MCP OAuth 配置只允许 HTTP/SSE

`.whcode/mcp.json` 的服务器对象在既有字段外可选 `oauth`：

```json
{
  "type": "authorization_code | client_credentials",
  "clientId": "可选；authorization_code 省略时尝试动态注册",
  "clientSecret": "仅 confidential client 或 client_credentials 必填",
  "scope": "可选",
  "clientName": "可选",
  "redirectPath": "可选，默认 /oauth/callback/mcp/<serverName>"
}
```

校验：stdio 服务器出现 `oauth` 即拒绝；`authorization_code` 必须能构造 localhost redirect；`client_credentials` 必须有 `clientId` 与 `clientSecret`；未知字段、空 `type`、非 http(s) 授权端点均拒绝。

### D4 OAuth 授权码与机器凭据流程

`whcode-mcp::oauth_flow` 在既有原语上补可测的网络流程：

1. 从资源 URL 读取 PRM（RFC 9728）发现授权服务器；对每个 issuer 读取 AS 元数据（RFC 8414），缺 `code_challenge_methods_supported` 即拒绝，不降级 `plain`。
2. `authorization_code`：固定 `clientId` 或向 `registration_endpoint` 动态注册（RFC 7591）；生成 PKCE S256 与随机 `state`；构造 `http(s)` 授权 URL 并携带 RFC 8707 `resource`；监听 `127.0.0.1:0` 随机端口回调；state 不匹配回 400；code 换 token 携带同一 `client_id`、PKCE verifier、`resource`。
3. `client_credentials`：token 端点请求以 HTTP Basic 携带 `client_id`／`client_secret`，表单同时带 `grant_type`／`client_id`／可选 `scope`；不进入浏览器流程。
4. 访问令牌只经 `Authorization: Bearer`；HTTP 401 且存在可用令牌时，最多重连一次；刷新令牌仅用于同一缓存键与配置键，刷新失败即失效并重新走交互授权。
5. 默认不自动打开系统浏览器；CLI 提供 `whcode mcp auth login|status|clear`。`login` 打印待授权 URL 后在调用线程同步等待回调并交换令牌（预算默认 300 秒），不引入后台常驻授权事务；`status` 只读存在态与过期时间；`clear` 撤销凭据。

### D5 令牌持久化：OS 凭据库为主，文件回退

`whcode-platform` 新增 `credentials` 模块，作为平台差异集中层的一部分：

- 首选 `keyring` 4.2.0（当前稳定版，MIT OR Apache-2.0，2026-12-28 核验；仅启用 `windows-native-keyring-store`），目标名 `whcode/mcp-oauth/<工作区哈希>/<服务器名>`，账户名 `oauth`；`Debug`、错误与日志只显示目标名，不显示令牌。
- 文件回退：用户配置目录 `mcp-oauth/<工作区哈希>/<服务器名>.json`，经平台私有目录与文件 API 创建（Unix `0600`／目录 `0700`，Windows 走 ADR-134 私有 ACL）；同一回退文件包含令牌、刷新令牌、过期时刻与配置键；Unix 写入为同目录临时文件＋原子替换，Windows 为私有文件截断写＋同步；不保留上一版本。文件回退在状态与文档中标明残余风险。
- 失败策略：凭据库不可用时，若用户显式允许回退则写文件；否则显式失败。禁止在日志、事件、审计、测试断言中插值令牌、刷新令牌、PKCE verifier、授权 code 或 client secret。

### D6 CLI 授权入口

`whcode mcp` 增加 `auth` 子命令：`login` 执行授权码交互或机器凭据换取并保存令牌（不自动打开浏览器，输出只含服务器名与后端名）；`status` 只读配置与令牌存在态（不输出值）；`clear` 撤销凭据库条目并删除回退文件。能力登记 `mcp.auth.login`／`mcp.auth.status`／`mcp.auth.clear`；GUI／Web 后续批次可按同一 app 服务入口接入，不新增共享可变单例。

## 3. 正负和解

- **正面**：受保护 MCP 服务器可开箱授权；令牌不进日志/事件/UI；目录缓存跨 turn 复用且四重有界；并行握手有直接证据；协议版本矩阵补齐第四版。
- **负面**：新增 `keyring` 依赖与供应链面；文件回退仍可能被同一用户进程读取；CLI 授权是显式同步操作，未实现上游两阶段后台续授权；GUI/Web 授权按钮待后续；缓存跨 turn 增加装配根状态。
- **承担者**：用户承担一次性授权与回退文件风险；维护者承担凭据面复审；前端后续批次承担显式入口体验。
- **和解理由**：以“OS 凭据库优先、显式文件回退、无凭据即拒绝”替代“无 OAuth 或明文长期落盘”；同步 CLI 等待避免后台事务与端口泄漏；缓存只存公开目录元数据，不存工具输出或凭据。

## 4. 已知限制与失效条件

1. **未实现两阶段后台授权事务**：上游设计允许 session 15 秒 caller 预算与 300 秒事务寿命分离；本 ADR 只实现同步 `wait`，会话遇到缺令牌时返回显式待授权提示，不后台继续。失效条件：出现真实交互式 MCP 用户授权需求且需要非阻塞会话时，补设计档案并复审。
2. **文件回退不是同用户恶意软件防线**：OS 凭据库按用户隔离，文件回退只防离线窃取与其他用户；不得把文件回退表述为加密。失效条件：keyring 依赖不可用策略变化、headless 部署常态化或用户要求密文库时，改按 ADR-139 裁定扩展密文后端。
3. **HTTP 传输不订阅 `notifications/tools/list_changed`**：缓存失效依赖键变化、会话失效与显式调用。失效条件：真实服务器推送该通知成为需求时，在 `HttpTransport` 补 SSE 通知解析与失效接线。
4. **DCR 只实现当前规范最小闭环**：不实现 OAuth Client ID Metadata Document、scope 联合策略或 refresh-token 跨进程单飞。失效条件：目标授权服务器要求上述机制时补档案与协议测试。
5. **keyring 依赖线变化**：版本从 4.2.0 漂移、Windows 后端 API 变化或出现安全公告时，先做 cargo-deny 与供应链复核再升级。失效条件：`cargo tree -i keyring` 结果或上游许可证变化时复审。

## 5. 三重时间

- **过去来源**：ADR-054 只落 stdio 最小集；ADR-055 明确 OAuth 等真实矛盾；ADR-104／125 建立工作区信任与用户配置目录模型；ZCode 4.2.0 已有 OAuth 与目录缓存参考文档。
- **现在证据**（2026-12-28）：`whcode_mcp::manager` 已调用 `run_bounded(io_gate())`；`whcode_mcp::oauth` 已有 PKCE／元数据／令牌解析与脱敏；`whcode_mcp::cache` 已有四重上限测试；`Cargo.toml` 无 `keyring`；MCP 2025-11-25 与相关 RFC 已联网核验；keyring 4.2.0 许可证与 Windows 后端已核验。
- **将来失效条件**：MCP Authorization 换版或要求 Client ID Metadata Document；目标服务器不使用 DCR 而要求 client assertion；缓存跨轮复用造成陈旧工具被模型调用；OS 凭据库策略不可用时需要密文库或硬件绑定。

## 6. 复审触发（绑定命令＋判定）

| 触发 | 命令 | 判定 |
|---|---|---|
| 明文令牌落库或日志 | `git grep -n "access_token\|refresh_token\|client_secret\|code_verifier" -- crates docs/guides` | 命中且不在解析/脱敏实现或 ADR 证据时复审 |
| keyring 依赖变化 | `cargo tree -i keyring` | 版本不是 4.2.0 或许可证变化时安全复审 |
| 并行握手上限漂移 | `git grep -n "run_bounded(.*io_gate" crates/whcode-mcp/src/manager.rs` | 无命中即复审；门限常量变化即复审 |
| 缓存跨轮共享缺失 | `git grep -n "ToolCatalogCache" crates/whcode-app/src crates/whcode-mcp/src/manager.rs` | 无命中或缓存未注入 `LlmContext` 即复审 |
| OAuth 配置面漂移 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- docs-style` | 失败即阻断 |
| 矩阵漂移 | `cargo test -p whcode-tests --test whcode4_parity` | 失败即先更新 `z.I.037`／`z.I.039`／`z.I.040`／`z.I.041` |
| 标准基线漂移 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- standards-baseline` | OAuth 行版本或复审条件变化时复审 |
