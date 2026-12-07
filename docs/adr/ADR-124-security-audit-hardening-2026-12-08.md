# ADR-124：全量安全审计加固（依赖升级、路径守卫、Web 安全头、本地文件权限、终端消毒）

- **状态**：已批准（2026-12-08 用户指令“复核后解决所有问题，不计成本”）
- **关联**：NFR-215（内存安全）、NFR-219（安全反教条）、FR-729（工具路径边界）、FR-606（Web
  回环默认）、ADR-040（证书库与信任装配）、ADR-070（shell 治理）、ADR-112（多模态路径判定边界）、
  `SECURITY.md`、`docs/guides/standards-baseline.md`（RustSec／OWASP 参照）
- **上游依据**：RustSec Advisory Database（经 OSV 分发，2026-12-07 全量查询 699 个锁定包）、
  Apache Arrow RUSTSEC-2026-0442、serde_json RUSTSEC-2026-0649／0650、curve25519-dalek
  RUSTSEC-2026-0620、rustix RUSTSEC-2026-0486、lru RUSTSEC-2026-0253；OWASP ASVS 5.x 的
  输出编码与安全头条目（仅作思想参照，不作合规声明）

## 1. 问题

2026-12-07 的全量安全审计（用户指令）覆盖十面，结论为：代码层无高危缺陷、门禁全绿，但存在
依赖层与纵深防御缺口：

1. `serde_json` 1.0.154 命中两条 advisory（不可信 JSON 解析栈溢出；`RawValue` 跳过校验）——
   本仓在 LLM 响应、事件载荷、工具参数与 MCP 协议等路径大量解析不可信 JSON；
2. `curve25519-dalek` 5.0.0 的 AVX-512 后端标量乘法算术缺陷，位于 SSH 认证链
   （`russh` → `ed25519-dalek`）；
3. `arrow-data` 60.0.0 的 RunEndEncoded 越界读（经 `duckdb` crate 间接引入）；
4. `rustix` 1.1.5 的 xattr 零长度缓冲区未初始化字节问题（Wayland 剪贴板链，非 Windows 验收目标）；
5. `lru` 0.16.4 的 `pop()` panic 安全导致潜在 use-after-free（GUI 字体栈）；
6. 工具路径解析只做词法绑定，工作区内符号链接可指向工作区外目标；
7. Web 响应只有 `content-type`，缺 CSP、`nosniff`、防嵌套与 Referrer 策略；
8. SSH 主机私钥与工作区数据库文件在 Unix 上未显式收紧权限；
9. TUI／CUI 展示边界没有统一剥离终端控制序列。

## 2. 决策

### 2.1 依赖升级（已实施）

- `serde_json` 1.0.154 → **1.0.157**（两条 advisory 的修复版本，crates.io 索引已核验）；
- `curve25519-dalek` 5.0.0 → **5.1.0**（`ed25519-dalek` 的 `^5.0.0` 约束允许，SSH 测试通过）；
- `rustix` 1.1.5 → **1.1.6**（补丁级）；
- 全部 12 个 `arrow-*` 60.0.0 → **60.2.0**（`duckdb` crate 的 `^60` 约束允许；越界读修复
  自 60.1.0 起）。

### 2.2 不 patch 的依赖（复核结论）

- `lru` 0.16.4：唯一上游 `cryoglyph` 0.1.0 锁定 `^0.16` 且从不调用 `LruCache::pop`（全源码检索
  无 `.pop(` 调用），advisory 的触发条件（存储键的 `Drop` panic）在本仓用法下不可达。不做
  vendor backport：维护成本高于真实风险，跟踪 `cryoglyph` 上游升级。
- `chrono`、`pin-utils`、`ttf-parser`：仅被标记 unmaintained，无已知漏洞；分别来自
  `arrow`、`iced_futures`（wasm）与 `cosmic-text`，跟踪上游替代。

### 2.3 路径符号链接守卫（已实施）

`whcode-tools::paths` 新增 `ensure_within_workspace`：沿路径向上找第一个可判定组件，
已存在组件 `canonicalize` 后必须以规范化工作区根为前缀；断链符号链接直接拒绝（fail
closed）。`read_file`／`write_file`／`edit_file`／`list_dir`、交付物登记与 LSP 查询路径
在词法绑定后统一调用。ADR-112 的“调用方追加 canonicalize”约定由此在工具面落地。

### 2.4 Web 安全响应头（已实施）

`render_response` 对非 101 响应统一追加（已显式设置同名头时不重复）：
`x-content-type-options: nosniff`、`x-frame-options: DENY`、`referrer-policy: no-referrer`、
`content-security-policy: default-src 'self'; script-src 'self'; style-src 'self';
img-src 'self' data:; connect-src 'self' ws: wss:; object-src 'none'; base-uri 'none';
form-action 'self'; frame-ancestors 'none'`。CSP 不含 `unsafe-inline`：前端资源全部为同源
外部文件（无内联脚本／样式）。

### 2.5 本地文件权限（已实施）

- SSH 主机私钥：临时文件写盘后、rename 前调用 `whcode_platform::restrict_private_file`
  （Unix 0600，rename 保留权限；Windows 继承工作区 ACL，ADR-040 同一信任边界）。为此
  `whcode-ssh` 新增对 `whcode-platform` 的依赖（叶子工具 crate，不引入平台分支扩散）。
- 工作区数据库 `whcode.duckdb`：打开后立即收紧为 0600（Unix），失败即拒绝启动。
- 目录权限与备份文件不在本次收紧范围：工作区可能是共享仓库根目录，改目录权限会改变既有
  多用户语义；该边界记录于 §6。

### 2.6 终端控制序列消毒（已实施）

`whcode-domain::text::strip_terminal_controls`：移除 C0（保留 `\n`、`\t`）、DEL 与 C1。
TUI 在自绘后端的 `draw` 写入缓冲前过滤单元格文本；CUI 在 `Styler::record`／`table`
加样式前过滤内容。样式只由前端生成，内容永不携带转义序列。

## 3. 威胁模型

- **资产**：工作区外文件、用户凭据与私钥、终端会话状态、数据库中的会话与事件正文。
- **T1 恶意仓库经模型工具读取工作区外数据**（符号链接）：缓解为 §2.3 的 canonicalize 前缀
  检查与断链拒绝；残余风险为作业系统级挂接点（junction／mount）在 `canonicalize` 语义下
  仍解析到真实路径，前缀检查覆盖。
- **T2 不可信 JSON 触发内存耗尽或解析绕过**：缓解为 §2.1 的 serde_json 修复版本。
- **T3 SSH 认证链数学错误**：缓解为 §2.1 的 curve25519-dalek 修复版本；AVX-512 运行时可达
  性依赖 CPU，测试只能覆盖功能正确性，不作指令集级承诺。
- **T4 同机其他用户读取私钥或数据库**：缓解为 §2.5 的 0600；Windows 依赖 ACL 继承。
- **T5 恶意内容注入终端序列（OSC 52 剪贴板、标题、光标）**：缓解为 §2.6 的展示边界过滤。
- **T6 点击劫持与 MIME 嗅探**：缓解为 §2.4 的响应头。

## 4. 正负和解

- **正面**：关闭两条真实的高危解析缺陷；SSH 数学缺陷与两条中危依赖缺陷随版本线清除；
  四个纵深缺口有可执行测试。
- **负面与代价**：`arrow` 升级扩大构建缓存失效范围；`whcode-ssh` 新增一个内部依赖边；
  CSP 可能在未来引入内联资源时阻止页面（有测试覆盖现有页面，变更会被及时发现）；
  canonicalize 在每次工具路径解析上多一次文件系统访问（O(路径深度)，相对工具 I/O 可忽略）。
- **承担者**：维护者承担依赖跟踪与 CSP 兼容；用户承担符号链接目标必须位于工作区内的新
  限制（安全收紧，失败方向为拒绝而非放行）。

## 5. 三重时间

- **过去来源**：NFR-215／219 的安全基线、ADR-040 的私钥权限约定、ADR-070 的治理化执行、
  ADR-112 的路径判定边界声明、RustSec 的公开 advisory。
- **现在证据**：全量测试 79 组、1917 通过、0 失败；clippy `-D warnings`；契约测试
  `layering`（含零 unsafe 继承）与 `layout`；Code Scanning 0 条 open 告警；OSV 查询
  699 包；`check-actions` 离线 SHA 门禁。
- **将来失效条件**：上游修复版本被撤回或 advisory 更新；`duckdb` crate 升级后 `arrow`
  版本约束变化；`cryoglyph` 升级 `lru`；CSP 与新增前端资源冲突；Windows ACL 信任边界被
  改变。

## 6. 已知限制与失效条件

- `cargo audit` 在本次环境因 GitHub 不可达而阻塞，依赖查询改用 OSV API（同一 RustSec 数据
  源的官方分发）；恢复网络后应重跑 `cargo audit` 交叉验证。复审触发：
  `cargo audit` 可用时立即复核。
- `arrow-data` 已升到 60.2.0，但 `duckdb` crate 未来若回退或另立版本线，需重新查询 OSV；
  复审触发：`cargo update -p duckdb` 或 `Cargo.lock` 中 `duckdb` 版本变化时。
- `lru` 的不可达结论基于 `cryoglyph` 0.1.0 不调用 `pop`；复审触发：
  `cargo tree -i lru@0.16.4` 变化或 `cryoglyph` 升级时。
- `chrono`／`pin-utils`／`ttf-parser` 的 unmaintained 状态无代码级修复；复审触发：上游替代
  版本出现在 `cargo update` 的可用更新清单时。
- 目录与备份文件权限、Windows ACL 细节不在本次收紧范围；复审触发：出现多用户共享工作区
  的安全事件或用户要求时。
- AVX-512 后端的运行时可达性未做指令集级实测；复审触发：SSH 认证出现可复现的数学不一致
  报告时。
