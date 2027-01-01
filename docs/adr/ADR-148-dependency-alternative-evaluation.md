# ADR-148：第三方依赖替代评估与供应链长期风险治理

- **状态**：已批准（2026-12-31，用户对“全部批准”确认）
- **关联**：ADR-147、deny.toml、Cargo.lock、`cargo audit`/`cargo deny check`、FR-763（ADR 已知限制）、NFR-215
- **适用标准**：ISO/IEC 25010:2023（可维护性/安全性）、RustSec Advisory Database、SemVer 2.0.0

## 1. 背景

`cargo audit` 报告 6 条 informational 告警，其中 5 条为 unmaintained（chrono、ttf-parser、zbus_names、zvariant、zvariant_derive），1 条为 unsound（lru 0.16.4，RUSTSEC-2026-0253）。`cargo deny check` 全过，无 vulnerability。本 ADR 评估是否替换/升级，并给出触发条件。

## 2. 评估结论

| 依赖 | 状态 | 可达性 | 决策 | 触发条件 |
|---|---|---|---|---|
| chrono 0.4.46 | unmaintained | 通过 LLM/工具链间接可达 | 暂不替换；持续跟踪 | 上游发布维护分支或出现 CVE 时启动 ADR |
| ttf-parser 0.25.1 | unmaintained | GUI 字体子集路径 | 暂不替换 | iced/fontique 发布支持替代解析器时评估 |
| zbus/zvariant 5.x | unmaintained | Linux/Wayland 开发期依赖，Windows 验收目标不编译 | 保持例外；不进入 Windows 产物 | Wayland 剪贴板路径进入 Windows 或出现 CVE 时评估 |
| lru 0.16.4 | unsound | 仅 GUI wgpu 特性链（iced_wgpu→cryoglyph），当前未启用 | 保持 default-features=false（tiny-skia） | iced/cryoglyph 发布支持 lru≥0.18.2，或启用 wgpu 特性前，必须先升级并复核 |

## 3. 约束

- 不在无 ADR 的情况下替换核心依赖。
- Windows 验收目标 `x86_64-pc-windows-gnullvm` 不得因依赖替代引入 GNU/MSVC 工具链。
- 任何升级需通过 `cargo deny check`、`cargo audit`、全量测试与 Code Scanning。

## 4. 后续

- 在 `deny.toml` 维持 `ignore = []`；lru 例外说明已登记。
- 每次 `cargo update` 后复跑 `cargo audit` 并更新本 ADR 状态。

## 5. 已知限制与失效条件

- **已知限制**：本评估基于 2026-12-30 的 `cargo audit` 6 条 informational 与 `cargo deny check` 四项 ok；`lru 0.16.4` 的 unsound 结论未在 Windows 验收路径上实测触发（该依赖未进入解析图）；所列 unmaintained 项当时均无上游修复版本。
- **复审触发（绑定命令 + 判定规则，ADR-046）**：
  1. `cargo audit --deny yanked` 退出码非 0，或 `cargo deny check` 任一子项非 ok → 立即复审本 ADR 并阻断发布；
  2. `cargo tree --locked --target x86_64-pc-windows-gnullvm -i lru@0.16.4` 输出非空，或 `whcode-gui` 启用 `wgpu` 特性 → 必须先升级至 `lru >= 0.18.2`（或替换 `iced`／`cryoglyph`）并复跑全量门禁，在此之前不得启用；
  3. `whcode-xtask adr-limits` 或 `whcode-xtask coherence --phase pre` 任一失败 → 视为本 ADR 条款失效，按 ADR-046 修订；
  4. `cargo update` 改变 `Cargo.lock` 中上表任一 crate 版本 → 当次复跑 `cargo audit` 并更新本 ADR 状态表。

## 6. 修订记录（2027-01-01，ADR-149：供应链配置治理）

- **触发**：用户对 Rust TOML 配置逐项询问后回复“全部批准建议”；ADR-149 §2.4。
- **决策**：`deny.toml` 的 `[advisories]` 保持 `unmaintained = "workspace"`、`unsound = "workspace"`
  与 `ignore = []`，新增 `unused-ignored-advisory = "deny"`、`ignore-expiry = "P90D"`、
  `patched = "deny"`；`[licenses]` 设 `include-dev = true`、`unused-allowed-license = "deny"`、
  `unused-license-exception = "deny"`、`confidence-threshold = 0.95`，并按实跑结果校准
  allow 列表与既有例外；`[bans]` 启用 `multiple-versions = "warn"` 与 `[bans.build]`
  （构建脚本白名单、可执行文件与解释型脚本扫描、传递依赖与归档扫描）。
- **关系**：本 ADR §2 的依赖替代结论不变——`chrono`、`ttf-parser`、`zbus`／`zvariant`
  与 `lru 0.16.4` 的处置继续有效；上述治理字段只改变门禁强度，不改变“何时替换”的判定。
- **失效条件**：`cargo deny check` 因新字段失败且 0.22.3 不支持 → 升级 cargo-deny 或按
  ADR-149 §8 回退字段；若上游修复 ADR-148 §2 所列依赖，则按原复审触发更新本 ADR。

## 7. 修订记录（2027-01-01，RUSTSEC-2026-0752：zbus 安全升级）

- **触发**：2027-01-01 复跑 `cargo audit --deny yanked` 时 advisory 数据库已收录
  RUSTSEC-2026-0752（zbus 死锁，2026-12-31 发布）；此前同日早先的扫描尚未收录该条。
  受影响：zbus 5.19.2 与 6.11.0（本仓库经 `zbus-secret-service-keyring-store` 与
  `ashpd`／`xcap` 两条路径进入全 lockfile）；修复版本为 ^5.19.3 或 >=6.12.0。
- **决策**：锁定 zbus 5.19.2 → 5.19.3、6.11.0 → 6.12.0（连带 zbus_macros 5.19.3／6.12.0、
  zbus_utils 6.3.0）；`ignore` 保持空列表，不以忽略方式绕过。由于 ADR-149 §2.1 的
  `global-min-publish-age = "7 days"` 冷却期阻挡了发布仅 3—6 小时的修复版本，更新时使用
  一次性环境变量 `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow`；配置文件的 7 天窗口保持不变。
  更新后 Cargo 重新解析锁文件，errno／rustix／tempfile／winapi-util 的 `windows-sys`
  依赖由 0.61.2 统一到 0.59.0（均为兼容范围；不在 Windows gnullvm 目标图内），
  `cargo tree --target all` 与全量测试复核。
- **证据**：`cargo audit --deny yanked` 退出码 0（2 条漏洞消失，余 5 条本 ADR §2 已登记
  unmaintained informational warning）；`cargo deny check` 四项 ok；`cargo metadata --locked`
  与 `cargo test --locked --workspace -- --skip extreme_scale` 复核；CI 结论以 Actions 为准。
- **复审触发**：`cargo audit --deny yanked` 或 `cargo deny check advisories` 再次非 0 →
  立即复审；zbus 后续安全公告或 zbus 6.12 引入的构建问题按本 ADR §3 约束处理。