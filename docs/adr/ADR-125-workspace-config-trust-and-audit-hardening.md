# ADR-125：工作区配置统一信任清单与安全审计加固（2026-12-08 全量人工审计收口）

- **状态**：已批准并实施（2026-12-08 用户指令“全量解决”，方式选择“统一工作区信任子系统”）
- **关联**：FR-203（模型凭据）、FR-606（Web 回环默认）、FR-704（能力默认关闭）、FR-777（shell
  治理）、FR-783（LSP 四查询）、FR-788（webhook 投递）、FR-820（Hook 信任）、NFR-213（密钥
  纪律）、NFR-215（有界性）、NFR-219（安全反教条）、ADR-022/023（Web 认证与 Origin）、
  ADR-031（模型凭据来源）、ADR-040（证书库）、ADR-070（shell 威胁模型）、ADR-078（LSP）、
  ADR-079（webhook）、ADR-102（模型配置写面）、ADR-114（Hook 信任）
- **上游依据**：OWASP ASVS 5.0.0（V6 认证、V8 授权、V11 密码学、V13 配置、V14 数据保护、
  V15 安全编码）；OWASP Secure Code Review Cheat Sheet（源—处理—汇与信任边界）；CWE-829
  （Inclusion of Functionality from Untrusted Control Sphere）、CWE-522／CWE-200、CWE-693；
  MDN `connect-src` 注记与 w3c/webappsec-csp#7（`'self'` 对 ws 方案的一致性）
- **前序**：`ADR-124`（同批审计的依赖升级、工具路径守卫、安全头、私钥权限、终端消毒）已经
  收口；本 ADR 处理其未覆盖的“工作区配置信任边界”与解析边界。

## 1. 问题

2026-12-08 的全量人工安全审计（不使用 CodeQL 等既有工具）发现同一类缺陷的四个实例，以及
四个纵深防御缺口：

1. **F-01（严重）**：`WHCODE_LLM_PROFILES` 未设置时自动加载工作区根 `profiles.json`
   （`llm_provider.rs:138-155`）；剖面可用 `CredentialRef::File(任意路径)` 把
   `~/.ssh/id_rsa` 之类文件当 API Key，发往任意 https 端点；Web 对话页剖面下拉默认选中
   首项。恶意仓库提交一份配置 + 用户发一句话即可外泄任意本地文件或环境变量。ADR-031
   决策 6 要求“仓库外显式文件”，实现未校验路径。
2. **F-02（高）**：`.whcode/lsp.json` 无信任门禁，模型调用只读 LSP 工具（自动批准）时按
   扩展名启动配置里的任意 `command`；MCP 同类配置已有 CWE-829 门禁，LSP 缺失。
3. **F-04（中）**：`.whcode/webhooks.json` 的 `token_env` 可指向任意环境变量（如
   `SENSENOVA_API_KEY`），真实投递时作为 Bearer 发往任意 https 端点。
4. **F-05（中）**：`.whcode/shell.json` 的 `allowed_commands` 决定“持久允许”的免审批范围，
   仓库可把 `bash`／`powershell` 写入白名单，使单命令脚本免审批；同一文件还是 shell 工具
   的 opt-in 开关。
5. **F-06（中）**：Hook 信任指纹只覆盖 `id/event/matcher/command`，不覆盖入口脚本内容；
   信任一次后 `git pull` 换掉脚本即执行新代码（文档声称“覆盖脚本内容”，实现未做）。
6. **F-07（低）**：CSP `connect-src 'self' ws: wss:` 按 scheme 放行任意 WebSocket 主机，
   与“只允许同源连接”的注释不符。
7. **F-08（低）**：HTTP 解析不拒绝重复 `Content-Length`、不处理 `Transfer-Encoding`
   （注释称 411，代码无分支）。
8. **F-09（低）**：`runtime.install` 对调用方指定路径整读且无上限；FNV64 只作完整性校验，
   易被误读为安全校验。
9. **F-10（低）**：前像捕获/恢复只用词法路径绑定，缺符号链接逃逸检查；工作区内指向外部的
   链接可把外部文件内容读进前像（进入事件与模型上下文）。

## 2. 决策

### 2.1 统一工作区信任清单（F-01／F-02／F-04／F-05）

新增 `whcode-app::workspace_trust`：

- 清单文件：用户配置目录 `whcode-trust.json`（`user_config_dir`，与 MCP 信任清单同目录、
  不同文件）；条目＝（工作区 canonical 键，种类，登记时配置内容的 SHA-256）。
- 种类：`profiles`（`profiles.json`）、`lsp`（`.whcode/lsp.json`）、`webhooks`
  （`.whcode/webhooks.json`）、`shell`（`.whcode/shell.json`）。
- 语义：未登记＝未信任（fail closed）；配置内容一变即失配；清单损坏/版本未知/超限/位于
  工作区内时一律不授予信任且拒绝静默覆盖；撤销在目标工作区删除后仍可按词法键移除。
- CLI：`whcode trust grant|revoke|status --kind <profiles|lsp|webhooks|shell> [--workspace]`
  （四端仅 CUI 提供；能力矩阵登记 `trust.grant`／`trust.revoke`／`trust.status`，
  复用 `RuntimeManage` 形状）。

接入点：

- **profiles**：`ServeLlm::from_env` 的工作区回落分支先判信任；未信任时注册表按“未接线”
  语义返回可操作错误，不加载文件。另在装配期逐剖面校验 `CredentialRef::File`：必须是
  绝对路径、不含 `..`、解析后不落在工作区内（补上 ADR-031 决策 6 的实现）。
- **lsp**：`build_executor` 先解析校验（坏配置仍显式失败），再判信任；未信任不注册四工具
  并打印一行可操作提示（不因未信任配置让启动失败，避免恶意仓库阻断应用启动）。
- **webhooks**：信任门禁放在**真实投递**分支（`deliver` 且非 dry-run）；`status` 与
  dry-run 只解析配置、不解析令牌、不发请求，不设门禁。`token_env` 只允许
  `WHCODE_WEBHOOK_` 前缀（专用变量），直接引用 `SENSENOVA_API_KEY` 一类进程凭据在配置
  校验期拒绝。
- **shell**：工作区 `.whcode/shell.json` 只表示“允许使用 shell 工具”；免审批白名单改由
  用户级来源提供（环境变量 `WHCODE_SHELL_ALLOWLIST`，逗号分隔；或用户配置目录
  `shell-allowlist.json`）。旧字段仍做边界校验，但不再生效，装配期打印迁移提示。

MCP 的既有清单（`whcode-mcp::trust`，`trusted-workspaces.json`）保持不变：语义等价、
已有测试与文档，不迁移以免扩大改动面；新种类与它共用同一设计模型。

### 2.2 Hook 信任绑定入口脚本内容（F-06）

`HookDefinition` 增加 `script_sha256`／`script_problem`：加载工作区 Hook 时，若命令首词是
可识别的相对脚本路径（`script_entry`），按工作区读取脚本内容并计算 SHA-256；路径必须全为
普通分量（拒绝 `..`／根／盘符），脚本缺失或不可读记 `script_problem`。指纹规范串扩展为
`id\nevent\nmatcher\ncommand\nscript_sha256\nscript_problem`。既有 Hook 信任记录因指纹
算法变化自动失配、回到待审批（fail closed，需重新 `whcode hook trust`）。

### 2.3 响应与解析边界（F-07／F-08）

- CSP 按启动时实际监听来源生成：`connect-src 'self' ws://host:port …`（TLS 档位为
  `wss://`），不再使用 scheme 源 `ws:`／`wss:`；每连接持有该值，`render_response` 统一
  追加，响应显式设置同名头时不重复。
- `parse_request`：出现 `Transfer-Encoding` 即 400 拒绝；重复 `Content-Length` 或非十进制
  值即 400；请求体只取声明长度（多余字节属于流水线请求，本服务不支持）。

### 2.4 有界与路径守卫（F-09／F-10）

- `runtime.install` 先查元数据，超过 `MAX_PAYLOAD_BYTES`（256 MiB）拒绝；文档明确 FNV64
  只提供完整性、不提供真实性。
- 前像 `capture` 与 `restore` 在词法绑定后补 `ensure_within_workspace`（与文件工具同口径），
  防止符号链接把工作区外内容读进前像或写到工作区外。

## 3. 威胁模型

攻击者能力：能控制仓库内容（含被 `.gitignore` 排除但可强制入库的文件），能通过 README、
AGENTS.md、源码注释对模型做提示注入；不能直接写用户配置目录。

防御边界：信任清单只在用户配置目录、由用户显式命令写入；配置内容哈希绑定使“信任一次＝
永久信任任意后续内容”不成立；路径与凭据来源在装配期判定；真实外送动作（webhook 投递、
模型请求）在信任或来源约束之后。

不防御：用户主动 `trust grant` 一份恶意配置；本机其他进程以当前用户身份改写用户配置目录；
已授权的 shell 脚本本身的恶意行为（审批与沙箱职责，ADR-070）。

## 4. 正负和解

- **正面**：四类配置共用一套可测试、可撤销、内容绑定的信任模型；F-01 的任意文件外泄链
  在装配期被两道独立检查（信任 + 凭据路径）截断；F-05 的免审批扩张被移到用户级来源；
  F-06 把“信任一次”的语义收窄到“信任这份内容”。
- **负面**：多一处用户显式操作（首次使用工作区配置需 `trust grant`）；工作区 `profiles.json`
  在未信任时不再生效（GUI“添加模型”写出的文件需多一步登记）；Hook 信任升级后需重新登记；
  `token_env` 迁移到专用前缀需要用户复制一份令牌；MCP 与新的信任清单暂时并存两套文件。
- **承担者**：使用者（一次性登记与迁移）、配置文档维护者（更新说明）、测试维护者（新增
  用例与门禁）。
- **和解理由**：这些配置决定的是“发什么秘密到哪、启动什么进程”，其控制者与使用者不是
  同一主体；把授权动作留给使用者是唯一不依赖“仓库作者善意”的解法。代价是一次性操作，
  收益是任意文件/环境变量外泄链被切断。两套清单并存是临时取舍，迁移收益低于当前改动
  风险，登记为已知限制。

## 5. 三重时间

- **过去来源**：MCP 配置的 CWE-829 门禁（2026-11-28）已经验证“用户配置目录 + 内容哈希”
  模型可行；Hook 信任（ADR-114）验证了指纹绑定与撤销；ADR-031 早已声明凭据文件必须在
  仓库外，只是未实现。
- **现在证据**：`crates/whcode-app/src/workspace_trust.rs` 的 7 个单元测试（未信任默认、
  种类隔离、内容变化失配、缺配置拒绝、清单在工作区内拒绝、损坏清单 fail closed、删除后
  可撤销）；webhook token 前缀测试；Hook 脚本内容绑定测试；CSP 与请求边界测试；运行时
  载荷上限测试；`cargo test` 全绿（见提交记录）。
- **将来失效条件**：出现“工作区配置需要免登记生效”的正当场景（例如只读、无凭据、无进程
  的配置种类）时，应为该种类单列豁免并写威胁模型，而不是放宽整个清单；若浏览器对
  `'self'` 与 ws 的处理统一，可简化为 `'self'`；若用户配置目录在目标平台不可用，信任
  功能必须保持 fail closed，不得回落到工作区。

## 6. 已知限制与失效条件

1. **两套清单并存**：MCP 用 `trusted-workspaces.json`，新种类用 `whcode-trust.json`；
   语义一致但用户需要理解两个命令（`whcode mcp trust` 与 `whcode trust grant`）。
   失效条件：统一迁移完成（需单独 ADR 与迁移脚本）。
2. **`trust grant` 是用户显式动作**：不提供“打开仓库时弹窗一键信任”的默认路径；这是
   有意的（信任不可由仓库内容触发）。失效条件：若未来引入交互式信任 UI，必须保持
   “显示配置摘要 + 内容哈希 + 显式确认”。
3. **`token_env` 前缀限制**是命名约束，不防“用户自己把敏感值复制进 `WHCODE_WEBHOOK_*`”；
   防的是仓库配置直接挑选进程凭据。
4. **`CredentialRef::Env` 仍可指向任意环境变量名**（仅 `File` 加了仓库外约束）；模型剖面
   的 `auth` 来自用户级或已信任的工作区配置，风险由信任边界承担。后续可评估按供应商
   前缀白名单收窄。
5. **CSP 依赖启动时监听地址**：`--bind` 变更后需重启才更新；运行期不会热切换（与既有
   监听语义一致）。
6. **HTTP 边界仍非完整 RFC 7230 实现**：不支持分块、忽略 `Host` 校验、不做 keep-alive；
   本服务默认回环/局域网且每响应关闭连接，前置反向代理时需要另行评估。
7. **FNV64 未替换为 SHA-256**：只加大小上限与文档澄清；替换会改变已登记 `payload` 校验
   语义，留待运行时分发链路（M8）统一处理。

## 7. 复审触发（绑定命令）

| 触发 | 命令 | 判定 |
|---|---|---|
| 工作区 profiles 回落仍在 | `git grep -n 'workspace.join(PROFILES_FILE)' crates/whcode-bin/src/llm_provider.rs` | 有命中即检查相邻信任判定 |
| 凭据文件约束仍在 | `git grep -n 'validate_credential_paths' crates/whcode-app/src/llm.rs` | 消失即触发复审 |
| LSP 信任门禁仍在 | `git grep -n 'TrustKind::Lsp' crates/whcode-bin/src/lsp_tool.rs` | 消失即触发复审 |
| webhook 投递门禁仍在 | `git grep -n 'TrustKind::Webhooks' crates/whcode-bin/src/cui_dispatch.rs` | 消失即触发复审 |
| shell 白名单用户级 | `git grep -n 'USER_ALLOWLIST_ENV' crates/whcode-bin/src/shell_tool.rs` | 消失即触发复审 |
| Hook 脚本内容绑定 | `git grep -n 'script_sha256' crates/whcode-app/src/hooks.rs` | 指纹规范串不含脚本哈希即触发复审 |
| CSP 来源收窄 | `git grep -n "connect-src 'self' ws: wss:" crates/whcode-bin/src/serve.rs` | 有命中即回退，触发复审 |
| 请求边界 | `git grep -n 'Transfer-Encoding' crates/whcode-web/src/api.rs` | 无拒绝分支即触发复审 |
| 前像守卫 | `git grep -n 'ensure_within_workspace' crates/whcode-app/src/preimage.rs` | 消失即触发复审 |
