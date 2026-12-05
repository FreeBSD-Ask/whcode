# Mimosa 封印扫描回执与 triage（2026-12-05）

**日期**：2026-12-05 | **提交**：`1f9d85f` | **性质**：治理分析（不承载需求承诺；结论转化为承诺须走 G0—G5 门禁，口径同 `research/` 规则，ADR-045）

本报告记录一次对仓库净树的 Mimosa 规范化安全扫描（`security-scan run`）与 28 条发现的分流判定。
扫描只做静态分析，未执行目标项目、未做运行时验证，不构成“项目安全”或“无风险”结论。

## 0. 任务认知卡

| 字段 | 内容 |
|---|---|
| 方向 | 用 Mimosa 对当前提交的仓库内容做一次可复核的封印扫描，逐条判定并处置 |
| 目标 | 覆盖与封印可复核；每条发现有着落；真实问题在代码层修复；误报写明证据与失效条件 |
| 用户意图 | 复述：解决 Mimosa 告警；不关闭阈值、不以忽略代替判定 |
| 非目标 | 不做运行时渗透；不把 `local/` 下的外部参考克隆计入本仓产品代码；不扩大平台验收范围 |
| 现有证据 | 扫描目录 `D:\WHCode-scan-out\scan-2026-12-05T10-40-06.557Z-219d4d0c556c`（仓库外）；去重前的逐条 JSON 在 `findings.json` |
| 手段（后置） | `git archive HEAD` 导出净树 → `security-scan run --output-dir` 封印扫描 → 逐类复核源码 |

## 1. 扫描口径

- 工具：Mimosa 插件 1.0.4（`payload/dist/cli.js`，bun 运行），引擎 `native`，`--no-triage` 之外的默认静态链路。
- 输入：`git archive 1f9d85f` 导出到 `D:\WHCode-scan-head`，不含 `local/`（外部参考克隆）、`vendor/`、`target/` 与任何未跟踪文件。
- 覆盖：`selectedFiles = parsedFiles = 319`，`truncated = false`，`readFailures = 0`，`parseFailures = 0`，覆盖状态 `complete`。
- 封印：`sealDigest = sha256:af606d5e5cbbb3e4c15d65b3b42e94225c4f4edbcddcd46109d68e1dfa49966a`。
- 结果：28 条（high 10、medium 18）；`suppressedTestContext = 1`。

## 2. 分类与判定

| 类别 | 条数 | 判定 | 依据 |
|---|---|---|---|
| `hardcoded-credential`（high） | 5 | 测试夹具，误报 | 全部位于 `#[cfg(test)]` 或测试辅助函数，值为 `sk-secret*`／`sk-abc123` 的假串，用途是验证脱敏与 Redacted 追踪；规则按“敏感键名 + 字符串字面量”匹配，与值是否为真实凭据无关（2026-12-05 探针：`api_key` 配任意值均命中，非敏感键名不命中）。 |
| `ssrf`（high） | 5 | 浏览器上下文误报 | 命中点为 `crates/whcode-web/frontend/*.js` 的 `fetch`，参数全部是同源相对路径（`/api/...`）或 `apiUrl("/api/...")`；浏览器前端不存在服务端 SSRF。真实风险是“携带 Bearer 令牌的请求被打到外部主机”，本轮已加同源守卫收口（§3）。 |
| `other-security`：xtask 命令行参数 → 文件路径操作（medium） | 12 | 本机开发工具，接受 | 参数由仓库维护者在本机显式给出；各门禁在仓库根内解析并做存在性/前缀校验，不接收远端输入。威胁模型不含“本机操作者攻击自己”。 |
| `other-security`：LLM 测试夹具 → 临时文件路径（medium） | 3 | 测试夹具，误报 | 命中点为 `http/client.rs` 测试里 `unique_temp_path("secret.txt")` 写假值再断言“错误信息不泄露凭据”；调用链标注的 `src/i18n.rs` 是测试辅助的共享路径工具。 |
| `other-security`：SSH serve 参数 → 主机密钥路径（medium） | 2 | 本机运维入口，接受 | `serve_ssh_blocking(params.workspace_dir)` 的目录来自本机 `--workspace` 旗标；主机密钥与授权清单是该目录下的固定相对路径。 |
| `other-security`：SSH serve 参数 → LSP 命令（medium） | 1 | 本机运维入口，接受 | `whcode-lsp/src/client.rs` 的 `Command::new(&server.command)` 执行的是工作区配置声明的 LSP 服务器；配置属本机信任域，工作区信任由 MCP/Hook 清单同口径管理（ADR-104）。 |

结论：28 条中 0 条为需要立即修复的产品代码缺陷；10 条 high 全部为测试夹具或浏览器前端误报。与 2026-11-28 的四工具扫描（64 条去重后 62 条误报、2 条真实问题已修）同一口径。

## 3. 本轮代码收口

**前端同源守卫**（`crates/whcode-web/frontend/app.js`）：`fetchJson`／`postJson` 在发出请求前要求路径必须是同源相对路径
（以 `/` 开头且不以 `//` 开头），否则抛出错误。39 个调用点当前全部传相对路径，行为不变；新增守卫阻止未来误传绝对地址时把
`Authorization: Bearer` 令牌发给外部主机。浏览器上下文无服务端 SSRF，但令牌外发是真实风险，故按最小改动落实。

## 4. 未处置项与复审触发

1. `hardcoded-credential` 与 `ssrf` 不通过改写测试值或混淆 `fetch` 调用“消除”：前者改值不影响规则命中，后者属浏览器上下文误报；
   两者以本报告为误报登记，扫描器升级或规则语义变化后复审。
2. 项目级 `mimosa status` 的 `inconclusive` 来自历史记录（2026-12-02 的 partial 覆盖）与本地 `local/` 参考克隆导致的整目录截断；
   净树扫描已是 `complete`。若要让项目级状态转为完整，需要把 `local/` 移出项目目录或在引擎提供排除配置后重跑，属环境决策，未擅自改动。
3. 本机 `mimosa doctor` 的 `ZCode hook`／`ZCode MCP` 两项 fail 来自“市场插件安装”与“独立安装布局（`~/.zcode/mimosa-zcode`）”的差异；
   Hook 与 MCP 的实际启用由宿主插件配置决定，不以该诊断项判定安全状态。
