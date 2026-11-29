# ADR-104：MCP 工作区信任（默认拒绝与用户级信任清单）

- **状态**：已批准（2026-11-28，用户“全部批准”；此前 2026-11-28 四工具安全扫描将该问题登记为 high 未修，修复方案经用户批准后落地）
- **关联**：ADR-054（MCP 客户端最小集）、CWE-829；`docs/guides/mcp-workspace-trust.md`；`docs/analysis/2026-11-28-multi-tool-security-scan.md` §4.1
- **上游依据**：CWE-829（Inclusion of Functionality from Untrusted Control Sphere）与 CWE-78（OS Command Injection）：工作区文件属于“被审数据”，不能为使用者授权。同类先例是编辑器与代理平台的 workspace trust 模型（VS Code Workspace Trust、Claude Code 项目信任）：把“仓库内容”与“用户授权”分离，默认拒绝，显式登记后放行。

## 问题

工作区 `.whcode/mcp.json` 由仓库作者控制，但此前会在每一轮对话自动连接并执行其中的服务器命令，使用者没有确认步骤：

- `crates/whcode-app/src/turn.rs:578`：每一轮调用 `McpManager::connect_workspace(request.workspace_root.as_deref())`，无用户确认。
- `crates/whcode-mcp/src/config.rs:16`：配置路径固定为 `<workspace>/.whcode/mcp.json`；`:20`／`:22` 只有字节与服务器数量上限，没有“谁授权”的判断。
- `crates/whcode-mcp/src/session.rs:202`：`Command::new(&config.command)` 直接启动子进程，随后追加 `args` 与 `env`。
- `docs/adr/ADR-054-mcp-client-minimal.md` 把“配置文件存在”表述为“显式 opt-in”，但该文件由工作区作者控制，不是使用者的确认。

影响：打开一个不受信任的仓库并让代理跑一轮，工作区就能让 WHCode 以当前用户权限执行任意命令（CWE-829，可落为 CWE-78）。攻击者不需要网络可达，只需要仓库被打开。

## 决策

1. **默认拒绝**：工作区声明了 enabled MCP 服务器、但工作区未被信任时，`connect_workspace` 返回空管理器，不执行任何命令；只附一条可操作告示（配置文件路径与信任命令），由既有 `connect_errors` 通道在下一轮 system 告示中呈现。
2. **信任决策存放在工作区之外**：用户配置目录下的 `trusted-workspaces.json`，每条记录保存 canonical path（Windows 去 `\\?\` 前缀并小写，Unix 原样）与登记时 `.whcode/mcp.json` 的 SHA-256，条目上限 4096。配置内容变化（如 `git pull` 替换上游文件）即失去信任，需要重新 `trust`。`WHCODE_CONFIG_DIR` 覆盖只接受绝对路径，相对路径或空值视为不可用（fail closed，不回落到平台默认）——否则清单会随当前目录漂移、可能落进工作区。清单缺失、损坏、不可读、版本不受支持（当前 `version=2`，兼容读取 `version=1` 但 v1 条目视为未信任）或条目超过上限时一律 fail closed（视为未信任），且损坏清单不会被静默覆盖。用户配置目录不可用时拒绝登记，所有工作区保持未信任。
3. **显式命令**：新增 `whcode mcp status|trust|untrust --workspace <目录>`。三个命令只读写信任清单与配置字节（用于计算哈希），不解析 MCP 配置、不启动服务器、不打开数据库；`untrust` 撤销后下一轮即停止启动；`trust` 要求工作区已有 `.whcode/mcp.json`，否则拒绝登记。
4. **写入可靠性**：清单写入走“同目录临时件 → flush → 替换”，替换失败时清单缺失仍 fail closed；信任键排序去重，重复登记幂等。
5. **测试与文档**：`trust.rs` 覆盖默认未信任、登记／撤销往返、配置变化失效与重新登记、损坏清单不覆盖、v1 清单需重新信任、缺少配置拒绝登记、路径不存在拒绝；集成测试覆盖“已信任可投影工具”与“未信任／空清单不启动任何服务器”。使用说明见 `docs/guides/mcp-workspace-trust.md`。

## 与批准方案的差异

批准方案原列了四项：用户级清单、首次确认交互、`--allow-workspace-mcp`／`--no-mcp` 开关、ADR 与失败路径测试。本版落地了第 1、4 项，并把“首次确认”实现为**默认拒绝＋可操作告示＋显式 CLI 登记**，而不是四端（TUI／GUI／CUI／Web）各做一次交互式确认：

- 未实现 `--allow-workspace-mcp`／`--no-mcp`：一次性开关会把“永久信任”与“本轮放行”混在一起，且难以审计；用户级清单＋`untrust` 已覆盖“临时查看”场景。
- 未实现逐服务器信任：信任单位是**整份工作区配置**，因为服务器命令与参数可以互相引用，逐条信任会制造“只信一半”的假安全。
- 四端交互式确认留待后续 ADR：需要先确定统一的 trust prompt 组件与持久化位置，本版以 fail closed 保证安全下限。

## 后果

- **行为变化**：升级后，未登记信任的工作区不再自动获得 MCP 工具；需要一次性执行 `whcode mcp trust --workspace <目录>`。信任绑定登记时的 `mcp.json` 内容，`git pull` 或上游更新改变配置后需要重新登记。这是有意的破坏性变更，CHANGELOG 与指南均已写明。
- **可审计**：信任清单在用户配置目录，可备份、可检查、可随时 `untrust`；工作区无法自我授权。
- **不影响**：没有 `.whcode/mcp.json` 的工作区仍返回空管理器（正确的空）；已信任工作区的启动行为与 ADR-054 一致。
- **残余暴露面**：信任是整份配置的信任，登记前应阅读文件中的命令与参数；该机制不替代操作系统权限，服务器仍以当前用户权限运行。

## 已知限制与失效条件

- 信任判断与进程启动之间没有文件锁：`connect_workspace` 先比对配置哈希，再读取并解析配置；两者之间仍有极窄窗口。哈希绑定消除了跨轮次（如 `git pull`）的配置替换，但不能防御同一轮内同时控制用户配置目录与工作区文件的攻击者；对抗环境应使用沙箱而非仅信任清单。
- 清单是明文 JSON，不含签名；能写用户配置目录的进程可以伪造信任。这与“用户级配置即可信”的既定信任模型一致，不提供跨用户或跨机器防篡改。
- 只覆盖 MCP：`.whcode/` 下的 skills／lsp／shell 配置若将来也引入自动执行面，需要各自评估是否复用同一信任清单。
- 信任键依赖 canonical path 与配置内容：工作区移动、符号链接目标变化、盘符映射变化或 `mcp.json` 内容变化后需要重新登记；旧位置即使已删除，仍可用原路径 `untrust` 按词法绝对键移除，避免同路径复用后自动信任。这是 fail closed 的代价，不是缺陷。
- 信任键经 `to_string_lossy` 生成：Unix 上非 UTF-8 路径中无法解码的字节会被替换符替代，理论上两个不同的非 UTF-8 路径可能得到同一键。当前验收平台（Windows 11 amd64）与 FreeBSD 证据通道都不把非 UTF-8 工作区路径纳入支持面；若将来支持，需改为字节级编码并升级清单 `version`。
- 交互式确认与逐服务器信任未实现（见“与批准方案的差异”）；在四端统一 trust prompt 落地前，用户可能把“没有告示”误读为“已信任”，指南已要求先 `status`。

## 复审触发

- 引入四端交互式 trust prompt，或新增 `--allow-workspace-mcp`／`--no-mcp` 一类一次性开关时，修订本 ADR。
- `.whcode/` 其他配置（skills／lsp／shell）引入自动执行面时，评估是否纳入同一信任清单并在此登记。
- ADR-054 的 MCP transport／配置格式变化，或信任清单格式升级（`version` 字段变更）时，复核迁移与 fail closed 行为。
- 安全扫描再次报告“工作区文件导致命令执行”类问题时，先核对本 ADR 的覆盖边界，再决定是修实现还是扩信任面。
