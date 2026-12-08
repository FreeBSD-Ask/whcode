# ADR-126：SSH 会话主体绑定公钥指纹（审计 F-03 收口）

- **状态**：已批准并实施（2026-12-08 用户指令“全量解决”）
- **关联**：FR-607（SSH 仅公钥认证）、FR-608（Shell 默认拒绝）、FR-611（仅公钥）、
  NFR-213（审计可归因）、ADR-013（SSH 远程开发边界）、ADR-030（SSH 前端边界）、ADR-125
  （同批审计收口）
- **上游依据**：CWE-290（Authentication Bypass by Spoofing）、CWE-639（Authorization
  Bypass Through User-Controlled Key）；OWASP ASVS 5.0.0 V6（认证）、V8（授权）

## 1. 问题

SSH 认证只校验公钥在 `authorized_keys` 中（`crates/whcode-ssh/src/server.rs:329-352`），
随后用**客户端自报用户名**构造会话主体：

```text
Actor::new(format!("ssh:{user}"), actor_capabilities)
```

而系统 Shell 的显式授权名单按 `actor.id` 匹配（`crates/whcode-ssh/src/policy.rs:237`）。
用户名由连接方任意指定，因此任何持有任一授权公钥的客户端，只要以名单内的用户名连接
（`ssh <名单内名字>@host`），就能命中“显式授权名单”，绕开“名单之外拒绝”的设计；审计
日志的主体字段同样可被伪造，归因失效。

当前 `SystemShell` 分支只判定与审计、不启动进程（M8 边界），所以尚未形成实际命令执行；
但权限判定本身已经错误，M8 接线后即为实际的授权绕过。

## 2. 决策

会话主体 id 改为**公钥指纹**派生：`ssh:SHA256:<base64>`（`principal_for_fingerprint`）。
用户名只写入审计明细（`user=… fingerprint=…`），不参与任何权限判定。

`SshPolicy::shell_actors` 的语义随之明确为“指纹主体名单”；配置方法：用
`ssh-keygen -lf <authorized_keys>` 取第二列指纹，前缀补 `ssh:`。默认策略仍是全关。

## 3. 威胁模型

- 攻击者持有**任一**授权公钥（授权模型是“这把钥匙可以进门”，不是“这个名字可以进门”）；
  没有授权公钥时不构成威胁。
- 攻击者可控输入：用户名、公钥注释、命令文本。
- 防御：主体从“密钥数据”派生，用户名/注释不进入主体；Shell 仍需开关打开且指纹在名单内。
- 不防御：私钥被盗（身份即失陷，属密钥管理）；用户在名单里填错指纹（配置错误）。

## 4. 正负和解

- **正面**：授权名单不再可被自报用户名冒用；审计主体与密钥一一对应，可归因；改动局限在
  SSH 主体构造与测试夹具，协议与命令白名单不变。
- **负面**：`shell_actors` 从“好记的名字”变成“长指纹”，配置可读性下降；既有按用户名写的
  名单（若有人使用）会失效，需要按指纹重写。当前默认策略为全关、仓库内无生产配置，影响面
  限于文档与测试。
- **承担者**：SSH 运维配置者（一次性改写名单）、文档维护者。
- **和解理由**：主体必须来自认证凭据本身，而不是同一次握手里另一个可自助声明的字段；
  这是认证系统的基本不变量。可读性代价用命令提示与文档补偿，不用安全性交换。

## 5. 三重时间

- **过去来源**：`authorized_keys` 按密钥授权的 OpenSSH 语义；本仓库 MCP 信任（ADR-125）与
  Hook 信任（ADR-114）都已采用“内容/凭据派生标识”的同一思路。
- **现在证据**：`principal_binds_public_key_fingerprint_not_username`（同钥不同名同主体、
  不同钥不同主体、主体不含用户名）；`shell_is_denied_by_default_and_structured_when_granted`
  改为按指纹名单放行；全量 `cargo test -p whcode-ssh` 通过。
- **将来失效条件**：若引入证书认证（`publickey` 证书的 principals），主体应改为证书
  principals 并保留指纹作审计；若换成密码/键盘交互（当前不提供），需要另一套主体来源。

## 6. 已知限制与失效条件

1. **所有授权公钥共享一套能力与 Shell 名单**（`SshServerConfig.actor_capabilities` 是单个
   集合）。本次只修“主体不可伪造”，不实现“按 key 分别授权”；后者需要 authorized_keys
   options 或旁挂清单，属独立任务。
2. **审计主体变化**：既有日志按 `ssh:<用户名>` 记录，升级后按 `ssh:SHA256:…`；历史日志
   不做迁移（审计是追加事实，不改写）。
3. **指纹比较非常量时间**（`authorized_contains` 字符串比较）：指纹是公开信息，不构成
   侧信道目标；若未来把主体用于秘密比较，需要改为常量时间。
4. **M8 未实现**：`SystemShell` 仍不启动子进程；本 ADR 只保证“判定正确”，执行面接线时
   必须复用同一主体做审计。

## 7. 复审触发（绑定命令）

| 触发 | 命令 | 判定 |
|---|---|---|
| 主体构造回退 | `git grep -n 'format!("ssh:{user}")' crates/whcode-ssh/src/server.rs` | 有命中即回退，触发复审 |
| 主体函数仍在 | `git grep -n 'principal_for_fingerprint' crates/whcode-ssh/src/server.rs` | 消失即触发复审 |
| 名单判定口径 | `git grep -n 'shell_actors.contains' crates/whcode-ssh/src/policy.rs` | 判定对象不再是 Actor id 即触发复审 |
