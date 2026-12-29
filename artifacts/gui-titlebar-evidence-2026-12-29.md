# GUI 无边框标题栏与窗控证据（z.M.074／ADR-146）

- **日期**：2026-12-29
- **范围**：z.M.074／FR-814／T443／Check 515；ADR-146 D1—D6
- **结论**：实现与本地单测／门禁证据已取得；Windows 10／11 × 普通／最大化四组合的
  真机截图与记录**未取得**（缺口登记见下文），不伪造、不勾选为已取得。

## 1. 已取得的证据（本地）

| 项 | 命令 | 结果 |
|---|---|---|
| 平台层单测（含 `iced` feature） | `cargo test -p whcode-platform --features iced --locked` | 58 passed（含 `window_platform_specific_follows_platform`） |
| GUI 单测 | `cargo test -p whcode-gui --locked` | 159 passed（含 `content_corner_radius_follows_windows_version_and_maximized`、`desktop_for_platform_matches_platform_style`、`window_maximized_updates_chrome_and_content_corner_radius`、`undecorated_window_renders_resize_bands_and_draft_bar`、`draft_state_uses_lightweight_top_bar`） |
| GUI 静态检查 | `cargo clippy -p whcode-gui --all-targets --locked -- -D warnings` | 零告警 |
| 格式 | `cargo fmt --all --check` | 通过 |
| 架构门禁 | `whcode-xtask arch-check` | OK（17 crate、0 条豁免） |
| 文风与换行 | `whcode-xtask docs-style`／`eol` | 无违规／0 违规 |
| 对等矩阵 | `whcode-xtask ui-matrix check` | surfaces=149 capabilities=90 licenses=23 |
| 对等契约 | `cargo test -p whcode-tests --test frontend_parity`／`--test whcode4_parity` | 10 passed／7 passed |

## 2. 未取得的证据（真机四组合）

| 组合 | 状态 | 说明 |
|---|---|---|
| Windows 11 普通窗口 | 未取得真机截图 | 本机为 Windows 11（build 26300）；单测覆盖口径裁决，真机截图待补 |
| Windows 11 最大化 | 未取得真机截图 | 待补 |
| Windows 10 普通窗口 | 未取得 | 本机无 Windows 10 环境 |
| Windows 10 最大化 | 未取得 | 本机无 Windows 10 环境 |

**原因**：CI 不跑桌面交互（ADR-146 已知限制 6：`platform-verification` 的 `desktop`
输入按既有门控执行，不作为 CI 通过判据）；本地只有 Windows 11 一台机器。

**复现步骤**（取得后回填本文件）：

1. 在 Windows 11 与 Windows 10 各一台机器上执行 `cargo run -p whcode-bin --release`；
2. 记录构建号：`reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion" /v CurrentBuild`；
3. 分别截图：普通窗口（内容面板保持既有外圆角与完整弱边框）与最大化
   （Windows 11 四角转直角；Windows 10 保持既有外圆角与完整弱边框）；
4. 人工核对：标题栏拖动、四缘四角八向缩放、标题栏右键系统菜单、主菜单按钮位于自绘
   窗控左侧、草稿态 48px 轻量拖拽顶栏、最大化切换时圆角即时跟随。

## 3. 缺口登记

按 ADR-146 D6：四组合真机证据由用户真机验收补齐；取得前 `Check 515` 不因本文件转为
已取得，矩阵 z.M.074 的“已对齐”只依据代码与单测证据，真机组合另登记为待补证据。
