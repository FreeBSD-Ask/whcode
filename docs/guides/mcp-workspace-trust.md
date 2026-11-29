# MCP 工作区信任

**适用版本**：0.1.0（M0 基线） | **日期**：2026-11-28 | **关联**：ADR-054、ADR-104、CWE-829

工作区里的 `.whcode/mcp.json` 由仓库作者控制，不是使用者的授权。WHCode 默认不执行
未登记信任的工作区 MCP 配置：即使配置文件存在，也不会启动其中的服务器命令，只在
下一轮对话的 system 告示里说明原因并给出信任命令。

信任决策存放在工作区之外的用户配置目录，按工作区的规范化路径与该路径下
`.whcode/mcp.json` 的 SHA-256 记录；配置内容变化后信任自动失效，撤销后下一轮即停止启动。

## 命令

```bash
whcode mcp status  --workspace <目录>   # 查看是否已信任（默认当前 --workspace）
whcode mcp trust   --workspace <目录>   # 登记信任，绑定当前 mcp.json 内容；配置变化需重新登记
whcode mcp untrust --workspace <目录>   # 撤销信任，下一轮起不再启动
```

`--workspace` 省略时使用全局 `--workspace`（默认当前目录）。三个命令只读写信任清单，
不解析 MCP 配置、不启动服务器、不打开数据库；`trust`／`status` 会读取 `mcp.json`
字节计算 SHA-256，但不进入配置解析。`trust` 要求工作区已有 `.whcode/mcp.json`；
没有配置时没有可执行内容，拒绝登记。`status`／`untrust` 允许目标已删除或移动；
`untrust` 按词法绝对路径移除旧条目，避免同一路径被新仓库复用后自动信任。

## 信任清单位置

按以下顺序取用户配置目录，清单文件名为 `trusted-workspaces.json`：

1. 环境变量 `WHCODE_CONFIG_DIR`（显式覆盖，必须是绝对路径；相对路径或空值视为不可用，
   所有工作区保持未信任）；
2. Windows：`%APPDATA%\whcode`，缺失时 `%USERPROFILE%\AppData\Roaming\whcode`；
3. Unix：`$XDG_CONFIG_HOME/whcode`，缺失时 `~/.config/whcode`；
4. 都不可用：拒绝登记，所有工作区保持未信任（fail closed）。

清单条目是 canonical path＋`mcp.json` SHA-256：Windows 去 `\\?\` 前缀并小写，Unix 保持
原样；配置内容变化即失去信任。清单是 `version=2` 的 JSON（兼容读取 `version=1`，但 v1
条目视为未信任，首次 `trust` 自动升级）；版本不受支持、条目超过 4096 条或文件损坏时
一律视为未信任，且不会静默覆盖损坏文件。

## 行为与边界

- 未信任：`connect_workspace` 返回空管理器，告示写明配置文件路径与信任命令；不执行任何命令。
- 已信任：按 `.whcode/mcp.json` 的 `enabled` 与上限启动服务器，与既有 ADR-054 行为一致。
- 信任是**整份工作区配置**的信任，不是逐服务器信任；登记前应阅读该文件列出的命令与参数。
- 不要信任来源不明的仓库；需要临时查看时先 `status`，确认命令后 `trust`，用完 `untrust`。
- 该机制不替代操作系统权限：以当前用户权限运行的服务器仍受文件系统与进程权限约束。
