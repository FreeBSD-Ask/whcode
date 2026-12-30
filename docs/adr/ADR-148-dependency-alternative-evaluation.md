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