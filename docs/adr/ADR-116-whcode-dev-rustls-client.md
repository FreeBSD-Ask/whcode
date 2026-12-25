# ADR-116：whcode-dev 引入 rustls 客户端（回环 TLS 冒烟判定全 Rust 化）

- **状态**：已批准（2026-12-04，用户指令：web-smoke 迁移选“引入 rustls 客户端依赖”）
- **关联**：ADR-023（Web 服务端）、ADR-040（入站 TLS 档位）、ADR-043／ADR-083（平台交付）、
  ADR-107（工具链 Rust-only）、T457／Check 529；
  `docs/guides/rust-toolchain-policy.md` §1、AGENTS.md §4
- **上游依据**：Rust `std` 无 TLS（标准库文档明示网络与安全子集边界）；rustls 0.23 文档
  （`ClientConfig::builder_with_root_certificates`、进程默认加密提供者）；RFC 9110
  （HTTP/1.1 语义，`Connection: close` 与消息体定界）；RFC 6125（hostname 校验）；
  `docs/guides/performance-and-concurrency.md` §2.3（工具面并发档案）

## 1. 问题

`web-smoke.py` 以 **https** 访问回环地址（ADR-040 默认档位），信任锚是 serve 启动时在
workspace 内生成的自签 `server-cert.pem`，hostname 与链校验保持开启；它判定
`/api/status`、`/api/sessions`、`/` 三个路由可用与关闭进程后的退出码，是 FR-603 的可归因
信号。迁移 T457 时该脚本仍是 Python，是 `build-release.yml` 与 FreeBSD 通道上最后几处
执行 Python 的步骤之一。

把判定迁入 `whcode-xtask` 有两个具体障碍：

1. **传输层**：Rust 标准库没有 TLS。工作区已锁 `rustls` 0.23.46（`whcode-app` 作服务端
   配置），但 `whcode-dev` 按 Cargo.toml 约定不依赖任何内部 crate，也无法安全地在 Rust
   内自写 TLS（NFR-215 禁 `unsafe`，第三方依赖内部的 unsafe 以锁定与审计控制）。
2. **优雅停止语义**：Python 用 `Popen.terminate()`，Unix 下是 SIGTERM（其接受集合含
   −15／143）；Rust 的 `Child::kill()` 在 Unix 下是 SIGKILL，`ExitStatus::code()` 返回
   `None`。该差异是 std 的安全 API 决定的，不是实现疏漏。

## 2. 决策

1. **客户端依赖（可选特性 `web-smoke`）**：`whcode-dev` 引入 `rustls` 0.23.46 与
   `rustls-pki-types` 1.15.1（均为 `Cargo.lock` 已锁版本，不新增供应链条目），并设为
   **可选依赖**，仅 `web-smoke` 特性启用。理由：`ring` 含 C 代码，若不门控，任何
   `cargo run -p whcode-dev`（含 `fetch-duckdb`）与 arm64 lane 的 `cargo build --workspace`
   都会在主机上编译 ring；arm64 lane 的主机是 msvc，cc-rs 会选中 PATH 上 llvm-mingw 的
   `clang` 编 msvc 目标并缺 MSVC 头（run 47238419960 实测 `assert.h`）。门控后只有调用
   `web-smoke` 的步骤（Windows amd64／arm64、FreeBSD）以 `--features web-smoke` 构建；
   该特性的单测由 CI 的“可选特性单测”步骤在 amd64 gnullvm 主机上单独覆盖。信任锚仅取
   workspace 内 `.whcode/certs/server-cert.pem` 一份，加载为 `RootCertStore` 根证书；
   hostname 与链校验保持开启（`ServerName::try_from("127.0.0.1")`＋`with_no_client_auth`），
   与 Python `ssl.create_default_context(cafile=…)` 同口径；不关闭任何校验，不加载系统根。
2. **自写 PEM 解析**：不启用 `rustls-pki-types` 的 `pem` feature（避免 feature 统一
   影响应用构建面），由 `whcode-dev` 自己完成 `-----BEGIN CERTIFICATE-----` 切分、
    base64 标准解码与 DER 校验（`CertificateDer` 长度一致性）。输入是本工具生成的
    workspace 内的证书，不是远端输入；解析失败按“无信号”显式报错。
3. **HTTP 由门禁自写**：HTTP/1.1 请求行与头部（`Host`／`Connection: close`）由 Rust
   拼装，响应用 `Content-Length` 或读到 EOF 定界；不引入 HTTP 客户端 crate（判定逻辑
   留在自研工具内，符合政策表对“数据面 DuckDB、判定面 Rust”的口径）。
4. **优雅停止判定改口径并显式登记**：判据由“`returncode ∈ {0,1,−15,143}`”改为
   **“终止请求后 10 秒内进程已退出（无残留）”**，detail 仍记录可观测的退出形态。理由：
   SIGTERM 无法由安全 Rust 发出；`kill`（SIGKILL／`TerminateProcess`）后必然退出，
   故该项只证明“可被停止且不残留”，不再证明“可优雅停止”。优雅停止由 serve 的
   Ctrl-C 路径（`whcode-bin/serve.rs` 的 shutdown flag）承担，属人工证据（与
   `tui-smoke` 的人工缺口登记同口径）。
5. **外部传输工具不引入**：不使用 `curl`／`gh` 等外部进程作 TLS 适配；决策逻辑与传输
   均在 Rust 内，唯一例外仍只有 `gh api`（Code Scanning 事实源，ADR-107 已登记）。

## 3. 形式审查（正负和解、三重时间）

- **正面**：CI 与本机判定同源；脚本可删；判定语义可与 Python 版逐字段对照；供应链无新
  条目。
- **负面**：`whcode-dev` 直接依赖面增加（编译时间与体积上升；`ring` 被再次引入构建）；
  优雅停止项的信号强度下降（从“可优雅停止”降为“可停止且无残留”）；自写 PEM／HTTP
  解析器需自行维护。
- **承担者**：工具链维护者（本批）；复审触发绑定命令，失效即回退到 Python 版（脚本
  保留到对照通过为止，删除按政策 §3“切换 CI 后删除”执行）。
- **过去来源**：TLS 服务端在 ADR-040 落定；rustls 随服务端进入工作区。
- **现在证据**：本 ADR 批准后实现，真实 `whcode serve --web` 上两版报告逐字段一致
  （等价对照落在 `artifacts/` 与本提交信息）。
- **将来失效条件**：serve 默认 TLS 档位或证书路径变化（ADR-040 修订）；`whcode-dev`
  依赖面需收敛（新 ADR）；rustls 升级至需要不同客户端配置的大版本。

## 4. 已知限制

- 只覆盖回环 https；不证明 TLS 配置正确（脚本注释原文口径不变）。
- 优雅停止项不证明可优雅停止（见 §2.4）。
- 证书 PEM 解析仅支持单一证书文件；多证书链与加密私钥不在本门禁范围。
- 请求超时（2 s）与就绪上限（30 s）沿用 Python 版常量。

## 5. 复审触发（绑定命令＋判定规则）

1. `cargo tree -p whcode-dev --depth 1` 不含 `rustls` ⇒ 依赖被移除或降级，触发复审。
2. `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- web-smoke --exe <exe> --json <a>` 与
   `cargo run --locked --quiet -p whcode-dev --bin whcode-xtask -- web-smoke --exe <exe> --json <b>`
   在同一份 serve 日志与会话上跑出的报告（workspace 归一化后）不逐字段一致 ⇒ 触发复审。
3. `grep -rn 'web-smoke' .github/workflows` 出现 Python 执行路径（未被登记）⇒ 触发复审。

## 修订记录

- **2026-12-26（判据路由修订，用户批准）**：就绪与信封判据由 `GET /api/status?session=`
  改为 `GET /api/chat/projection?session=`。原因：`GET /api/status` 已随 ADR-131 退役
  `spec.status` 管理面删除（提交 `c42f17a0`），现返 404；旧判据下 `platform-freebsd` 必红
  （run 51826317931 的 VM 日志为 `30s 内 /api/status 未就绪`），而 `/api/sessions` 与 `/`
  仍正常。信封判据同时收紧为“含 `schema_version` 且 `session_id` 等于冒烟会话”——只验
  “有 `schema_version`”时，任意返回 200 JSON 的路由都能冒充就绪；非 200 的探测结果在
  `WHCODE_WEB_SMOKE_DEBUG=1` 下打印（原先只打印传输错误，404 全程静默）。失效条件：
  投影路由改路径，或信封不再携带 `session_id`（触发 §5 复审触发 1）。
- **2026-12-04（平台补充）**：arm64 lane 的 xtask 门禁在 msvc 主机编译，llvm-mingw 的
  clang 会被 cc-rs 截走（`assert.h` 缺失，run 47238419960）；arm64 lane 收尾阶段为后续
  步骤摘除 llvm-mingw 并钉回 aarch64 msvc 主机工具链（与 platform-verification 的 ARM64
  交叉检查同口径）。
- **2026-12-04（实现补充）**：实测 `Connection: close` 下服务端发完响应直接关闭 TCP，不发 TLS close_notify，rustls 报 `unexpected-eof`；门禁按 HTTP/1.1 连接关闭定界处理（EOF 视为响应结束），并在头声明 `Content-Length` 时校验 body 读满（不足即失败），与 curl 同口径。另新增 `WHCODE_WEB_SMOKE_DEBUG=1` 时的探测失败原因打印（默认关闭）。
- **2026-12-04（首版）**：确立在 `whcode-dev` 引入 rustls 客户端、自写 PEM 与 HTTP/1.1、
  优雅停止判定改口径并登记、不引入外部传输工具；批准依据为用户 2026-12-04 指令。
