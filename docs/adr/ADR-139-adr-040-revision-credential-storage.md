# ADR-139：ADR-040 修订草案——凭据存储（Windows 凭据管理器与可选本地密文库）

- **状态**：已批准（2026-12-23 用户批准；ADR-040 的凭据存储面按本 ADR 实施）
- **日期**：2026-12-22
- **关联**：ADR-022（Web 认证与 Origin）、ADR-031（出站 TLS 边界）、ADR-032（四端对等）、
  ADR-040（TLS 证书库与 Web 内置证书）、ADR-124（安全审计加固）、ADR-132（恒定时间凭据比较）、
  ADR-134（Windows ACL 与私有目录）、FR-203（密钥来源）、NFR-213（密钥纪律）、
  NFR-215（零 unsafe）、NFR-218（退出权）、NFR-219（安全反教条）
- **上游依据**：ZCode `4.2.0`，commit `82a618d43999f50b22115cfba5d602ec2c6b9e8b`；
  `docs/analysis/credentials-json-code-audit.md`、`docs/desktop/*`、
  `packages/desktop/src/main/chromeCredentialManager.ts`、
  `packages/desktop/src/main/browserDataManager.ts`、
  `packages/services/src/credential/credentialService.ts`
- **责任人**：安全与可观察性负责人、LLM 变更维护者、Web 适配层负责人、凭据存储实现者
- **退出条件**：Windows 凭据存储 API 变化、需要跨平台或 headless 部署、需要硬件绑定
  （Windows Hello／TPM）、密钥丢失恢复流程不成立时，修订本 ADR 并给出迁移与回退证据。

## 1. 背景与矛盾

1. **ADR-040 的明文落盘**：ADR-040 决策 1 把 `server-key.pem`（入站 TLS 私钥，
   `external` 档，上限 16 KiB）放在 `<workspace>/.whcode/certs/`，并明确标注“**未加密**”；
   ADR-134 随后把目录收紧为 Unix `0700`、Windows 仅当前用户／SYSTEM／Administrators 的 ACL。
   ACL 防的是其他用户与越权目录，不防文件被复制后的离线读取。
2. **供应商密钥的来源受限**：`crates/whcode-llm/src/http/profile.rs` 的 `CredentialRef`
   只有 `Env(String)` 与 `File(PathBuf)` 两种；文件整读上限 64 KiB；`Secret` 的
   `Debug`／`Serialize` 恒为 `[REDACTED]`（FR-203／NFR-213 的现行防线）。
   即密钥只能来自环境变量或仓库外明文文件。
3. **矩阵差异**：`z.N.093`（凭据静态加密）登记为“有意差异”，许可证 LIC-009，
   差异写的是 ADR-040 的结论为不落库，代价是无本地密文库，复审触发是凭据存储 ADR 修订
   （`docs/matrices/zcode4-ui-parity.md`）。2026-12-22 的处置建议为“对齐（需 ADR-040 修订）”，
   已在用户批准下进入 ADR 起草，但 ADR 未批准前不实施
   （`specs/004-zcode420-full-alignment/inventory/disposition-proposal.md`）。
4. **上游形态**：上游把凭据放在本地凭据文件并由服务层读写（路径见文首，commit `82a618d4`）。
   本 ADR 只取其“凭据有存储与生命周期”的行为规格，不复制其文件格式、密钥派生或实现。
5. **矛盾**：用户要求“不落明文、可用、可迁移”，而操作系统凭据库有大小上限、依赖登录会话，
   且**不能防同一用户下的恶意进程**。任何“加密后即安全”的说法都是过度承诺。

## 2. 决策（建议项，逐条待批准）

以下编号 D1—D9 均为**建议**，用户可逐条采纳、修改或拒绝；未批准项不实施。

### D1 凭据范围

建议覆盖全部长期秘密：

| 类别 | 现状 | 建议 |
|---|---|---|
| LLM 供应商 API Key | `CredentialRef::{Env, File}` | 新增凭据库来源，Env／File 保留为显式回退 |
| 入站 TLS 私钥 | `.whcode/certs/server-key.pem` 明文 | 改为凭据库引用；文件删除或留空壳 |
| Web Bearer token | `--token-file` 指定的文件 | 可选迁入凭据库；服务启动仍可读文件 |
| MCP／OAuth 令牌 | 视实现而定 | 有则纳入同一接口 |

不纳入：CA 公共证书、TLS 档位设置、非秘密的 provider 配置。

### D2 主后端：Windows 凭据管理器

- 通过安全 Rust 包装（候选 `keyring` crate；其 Windows 后端、版本、特性与许可证须一手核验，
  目前只核到双许可 Apache-2.0／MIT，其余 `[待验证]`）调用系统凭据库；
  自有代码不得为此写 `unsafe`（NFR-215）。
- 凭据类型用通用凭据（`CRED_TYPE_GENERIC`），目标名形如
  `whcode/<工作区稳定哈希>/<类别>/<名称>`；目标名与用户名可出现明文标识，
  **不得含密钥本身**。
- 持久性建议 `CRED_PERSIST_LOCAL_MACHINE`（同一用户在同一计算机的后续登录会话可见），
  **不用** `CRED_PERSIST_ENTERPRISE`，避免凭据随漫游配置扩散。
- 大小上限（Microsoft 官方文档，2026-12-22 核验）：`CredentialBlob` 最大
  `CRED_MAX_CREDENTIAL_BLOB_SIZE`（`5 * 512` 字节，即 2560 字节）。
  超限必须拒绝并提示改用密文库，**不得截断**。
- 已知边界：凭据管理器按用户隔离，同一用户下的任何进程都可读取通用凭据；
  它防的是离线磁盘／备份窃取与其他用户，不防同用户恶意软件。此结论必须写入用户文档。

### D3 可选本地密文库

- 用途：超过 2560 字节的秘密、需要随工作区迁移或备份的秘密、无法使用凭据管理器的环境。
- 形态：`<workspace>/.whcode/vault.bin`（或用户显式路径），内容为
  “版本头＋KDF 参数＋nonce＋AEAD 密文＋校验标签”；AEAD 与 KDF 只选纯 Rust 实现，
  不引入第二个加密提供者，版本与许可证一手核验后登记（`[待验证]`）。
- 数据密钥（建议二选一，待裁定）：
  1. **凭据管理器保管随机数据密钥**：密文库只存密文，密钥在 Windows 凭据管理器；
     无口令，登录即可用；换机需同时迁移两项。
  2. **口令派生密钥**：Argon2id 等 KDF＋AEAD；可离线备份，但需要用户记住口令，
     并接受口令强度决定安全性。
- 文件权限：Unix `0600`、目录 `0700`；Windows 走 ADR-134 的私有 ACL。
  写入为同目录临时文件＋原子替换，保留上一版本备份。
- **禁止**：密钥、口令、派生中间值写入日志、事件、审计、崩溃转储与命令行参数。

### D4 DPAPI 的位置

- CNG DPAPI（`CryptProtectData`／`CryptUnprotectData`）默认绑定当前用户登录凭据，
  `CRYPTPROTECT_LOCAL_MACHINE` 则同机任何用户可解密；支持可选熵，并带完整性 MAC
  （Microsoft 官方文档，2026-12-22 核验）。
- DPAPI 调用同样是 Win32 级 API；在零 unsafe 下只能经安全包装依赖。若无可核验的包装，
  本 ADR 建议**不用 DPAPI**，由 D3 的凭据管理器保管密钥；若未来批准包装，
  也只能作为密文库密钥的额外一层，不替代凭据库。
- 不得把 `CRYPTPROTECT_LOCAL_MACHINE` 当作“加密”卖点：它只防离线拷贝，不防同机其他用户。

### D5 `CredentialRef` 扩展

- 新增变体（名称待定）：`Keyring { target, account }` 与 `Vault { entry }`；
  `Env`／`File` 保留以兼容与非 Windows 环境。
- 解析顺序显式：请求中指定的来源优先；无来源时按配置的默认后端；
  **不得**在凭据库缺失时静默改读明文文件，必须报错或由用户显式选择回退。
- `Debug` 只显示后端与目标名，不显示值；错误消息只写来源标识与补救方式。

### D6 迁移

- 独立命令（名待定）：`whcode credential migrate --from env|file --to keyring|vault`，
  默认 dry-run，`--apply` 才写。
- 步骤：读取源 → 校验非空与上限 → 写入目标 → 回读比对 → 报告“已迁移（值不显示）”。
- **不自动删除源**：迁移成功后提示用户自行删除明文文件或环境变量；
  删除需单独确认，且先备份。
- 幂等：重复执行不产生重复条目；同名冲突要求显式 `--replace`。
- 审计：写 `credential_store_change`（后端、目标名、动作、时间），不含值、不含长度。

### D7 日志与输出脱敏

- 沿用 `Secret` 的 `Debug`／`Serialize` 恒 `[REDACTED]`；新增的凭据类型同样实现。
- 错误、审计、事件、追踪不得插值密钥、口令、密文或 KDF 中间值；
  追踪默认 `redacted`，`full` 也不得包含凭据。
- 测试断言消息只写静态文案；不为诊断输出密钥长度或前缀。

### D8 失败与回退

| 情形 | 行为 |
|---|---|
| 凭据管理器不可用／被策略禁用 | 可操作错误（原因＋补救）；只有用户显式配置才回退 Env／File |
| 条目不存在 | 提示重新输入或迁移；不猜测、不空串 |
| 密文库解密失败 | fail closed：不覆盖、不删除，保留备份并提示恢复路径 |
| 口令错误 | 有界重试，不写审计正文，不泄漏区分信息 |
| 服务账户／无登录会话 | 登记为不支持凭据库；显式回退文件并警告 |
| 密钥轮换 | 写新条目成功后删旧条目；失败保留旧条目 |

### D9 禁止项

明文密钥不得写入 DuckDB、事件、审计正文、日志、崩溃转储、测试夹具、提交内容或命令行；
不得用 `mem::forget` 或 `Box::leak` 规避清理；队列与缓冲仍须有界（NFR-215）。

## 3. 威胁模型

- **资产**：供应商 API Key（可计费）、TLS 私钥（可冒充服务端）、Web Bearer token
  （可访问本机服务）、OAuth 刷新令牌。
- **对手与能力**：

| 对手 | 能否读取 | 本方案的作用 | 残余风险 |
|---|---|---|---|
| 其他 Windows 用户 | 否（凭据库按用户隔离） | 隔离 | 管理员可读取 |
| 拿到磁盘／备份的离线攻击者 | 无登录凭据时否 | OS 加密＋密文库密文 | 弱口令密文库可被离线爆破 |
| 同一用户下的恶意进程 | 是（凭据库不隔离同用户进程） | 减少长期明文驻留 | **无法防住**；只能缩短暴露窗口 |
| 日志、崩溃转储、遥测 | 否 | 脱敏与禁止插值 | 第三方崩溃收集器的未知行为 |
| 肩窥与截图 | 否 | 默认遮蔽、显式显示 | 用户主动显示后无法撤回 |
| 漫游配置同步 | 取决于持久性 | 只用本地持久性 | 用户自行同步时可能扩散 |

- **明确不承诺**：同用户恶意软件隔离、管理员隔离、硬件级防提取（无 TPM／Windows Hello
  绑定）、内存中密钥的绝对不落地（只能尽力 zeroize）。
- **证据判据**：凭据库读写回环测试、明文扫描（仓库与日志）、越权读取测试、
  迁移幂等测试、失败路径测试；CI 结论按 ADR-037 取得前标“未取得”。

## 4. 正负和解

- **正面**：供应商密钥与 TLS 私钥不再以明文长期落盘；凭据来源可枚举、可轮换、可审计；
  脱敏集中在一处；离线备份的安全性从“文件权限”提升到“用户登录凭据＋AEAD”。
- **负面**：
  1. 依赖 Windows 凭据库的可用性与策略，headless／服务账户可能不可用；
  2. 2560 字节上限使部分令牌必须走密文库；
  3. 同用户恶意软件仍可读取，安全性提升有限；
  4. 换机、重置用户配置或丢失口令会导致凭据不可恢复，需要恢复流程；
  5. 凭据库条目不随文件备份保存，备份策略变复杂；
  6. 新增第三方包装依赖与供应链审计面；
  7. 迁移命令与两套来源并存，增加用户困惑。
- **承担者**：用户承担口令与备份责任；运维承担 headless 限制；维护者承担依赖与迁移；
  安全复核人承担威胁模型与复审。
- **和解理由**：以“OS 凭据库为主、密文库为辅、Env／File 显式回退”替代“明文文件唯一来源”，
  在不违反零 unsafe 的前提下提高静态安全；同时如实说明同用户边界，
  不用“加密”掩盖不可防的攻击。

## 5. 三重时间

- **过去来源**：ADR-040（2026-10-25）把 TLS 私钥定为未加密文件并依赖 ACL；
  FR-203／NFR-213 只允许环境变量或仓库外文件；ADR-132 收口 token 比较；
  ADR-134 收紧 Windows ACL；矩阵 `z.N.093` 以 LIC-009 登记差异。
- **现在证据**（2026-12-22）：
  - `crates/whcode-llm/src/http/profile.rs`：`CredentialRef::{Env, File}`、64 KiB 文件上限、
    `Secret` 脱敏；
  - `docs/adr/ADR-040-tls-certificate-store.md`：`server-key.pem` 明文、16 KiB 上限；
  - `Cargo.toml` 与 `crates/*/Cargo.toml` 中没有 `keyring` 依赖（`git grep` 实测为空）；
  - Microsoft 官方文档：凭据 blob 上限 2560 字节、本地持久性语义、DPAPI 的用户／机器范围；
  - 上游凭据路径见文首，本 ADR 未复制其格式。
- **将来失效条件**：需要在 FreeBSD／headless 上同等能力；需要 Windows Hello／TPM；
  凭据库 API 或策略变化；供应商改为短时令牌使长期存储不再必要；
  密文库口令恢复流程被证明不可用。

## 6. 复审触发（绑定命令＋判定）

| 触发 | 命令 | 判定 |
|---|---|---|
| 明文私钥仍有写入路径 | `git grep -n "server-key.pem" -- crates` | 仍存在明文写入即复审 D1／D2 |
| 明文来源仍是生产默认 | `git grep -n -E "CredentialRef::(Env|File)" -- crates` | 迁移完成后仍有生产默认调用即复审 |
| 上游基线变化 | `git -C local/zcode-src log -1 --format=%H` | 不等于 `82a618d4` 即复审凭据面 |
| 凭据库依赖变化 | `cargo tree -i keyring` | 版本线变化或有安全公告即安全复审 |
| 代码扫描告警 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- code-scanning` | 凭据路径出现 open 告警即修复后再发布 |
| 脱敏回归 | `cargo test -p whcode-llm --lib` | 凭据相关测试失败即阻断 |
| 开发凭据未忽略 | `git check-ignore -v local/sensenova.env` | 无输出（未被忽略）即停止并修正 |
| 矩阵漂移 | `cargo test -p whcode-tests --test whcode4_parity` | 失败即先更新 `z.N.093` 行 |
| 文档门禁 | `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- docs-style` | 失败即修正本 ADR |

## 7. 待用户裁定事项（逐条）

1. 凭据范围是否包含 TLS 私钥、Bearer token 与 OAuth 令牌，还是只做供应商 API Key。
2. 是否批准“Windows 凭据管理器为主、本地密文库为辅”的双后端，还是只保留其一。
3. 密文库密钥用凭据管理器保管、口令派生，还是两者都提供。
4. 是否放弃 DPAPI，直到出现可核验的安全包装依赖。
5. 迁移是否必须显式 `--apply`，以及是否允许自动删除源文件（建议：不自动删除）。
6. 凭据库失败时是否允许显式回退 Env／File，还是只报错。
7. 本修订是并入 ADR-040，还是作为新 ADR 部分取代 ADR-040 决策 1（编号与归档方式待定）。

## 8. 未取得项

- `keyring` crate 的 Windows 后端选择、版本、特性与完整许可证核验：`[待验证]`。
- 可用的 DPAPI 安全包装依赖：未找到；D4 因此建议不用 DPAPI。
- Windows Hello／TPM 绑定：未设计。
- 凭据库读写、越权、迁移与失败路径的 CI 实测：未取得。
- 密文库的 AEAD／KDF 选型、版本、许可证与向量测试：未取得。
- FreeBSD 与无登录会话环境的等价能力：未取得。
- 上游凭据行为规格的逐条比对：未做，只登记路径与 commit。
