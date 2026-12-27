# 设计系统四端消费

**状态**：已实现 | **来源**：005 REC-001、`whcode-domain::design_tokens`、`whcode-domain::theme_tokens`

## 目标与范围

- 以 `whcode_domain::design_tokens` 为**数值单一事实源**，四端（CUI／TUI／GUI／Web）同角色同语义。
- 非目标：改动既有六套冻结主题色值（`amoled-night`、`eink-day`、`eink-night`、`terminal-green`、
  `whcode-day`、`whcode-night`，见 AGENTS.md §6）。

## 状态机与口径

- **角色与刻度**：`TypeRole` 共 9 个角色（`Xl`、`Lg`、`SettingsTitle`、`SettingsTitleLg`、`Base`、
  `Caption`、`Sm`、`Xs`、`TwoXs`）；`Radius` 6 档；`Elevation` 4 档；`Emphasis` 三档。
- **派生关系**：`theme_tokens::spec` 由 `design_tokens` 派生（圆角与字号刻度），GUI 经 `spec` 传递消费。
- **Web CSS 生成**：`whcode-web::web_css` 由 token 生成 `frontend/styles.css` 的哨兵区段
  （`BEGIN_SENTINEL`／`END_SENTINEL`），由 `examples/gen_web_css` 再生；`assets.rs` 以逐字节契约测试
  校验生成区段与渲染器一致。字号三档漂移已对齐：`--text-2xs: 9px`、`--text-xs: 10px`、`--text-sm: 12px`。
- **终端强调映射**：`TypeRole::terminal_emphasis()` 给出终端强调级别——标题类角色为 `Strong`，
  正文为 `Normal`，说明类为 `Muted`。CUI `format::Styler` 与 TUI `emphasis_modifier` 均由该映射驱动；
  TUI 为 `Strong→BOLD`、`Muted→DIM`、`Normal→无修饰`。终端样式受 TTY／`NO_COLOR`／`TERM=dumb`／`--json`
  门控（ADR-041 非颜色 ANSI）。
- **浮动层边框**：`Elevation::terminal_border()` 仅对 `Overlay` 与 `Attention` 返回真。

## 验收场景

1. **单一事实源**：`theme_tokens::spec` 的圆角与字号常量由 `design_tokens` 派生，不出现第二份数值。
2. **Web 逐字节契约**：`frontend/styles.css` 的哨兵区段与 `render_tokens_css()` 输出逐字节一致。
3. **终端强调映射**：`TypeRole::terminal_emphasis` 的 9 个角色映射符合三档语义；CUI 与 TUI 消费该映射。
4. **冻结色值不动**：六套主题的背景／前景色值保持不变（由主题契约测试保证）。
5. **eink 圆角为 0**：`eink` 主题在生成区段中圆角为 0。

## 回退

- 回退到上一版 `design_tokens` 数值并重新运行 `gen_web_css` 再生 CSS，再跑逐字节契约测试即可还原。
- 终端样式门控可逐项关闭（`NO_COLOR`、`TERM=dumb`、`--json`），不影响内容输出。

## 证据锚点

- 领域 token：`crates/whcode-domain/src/design_tokens.rs`（`TypeRole`、`Radius`、`Elevation`、`Emphasis`、
  `terminal_emphasis`、`terminal_border`）。
- 派生常量：`crates/whcode-domain/src/theme_tokens.rs`（`spec`）。
- Web 生成：`crates/whcode-web/src/web_css.rs`、`crates/whcode-web/examples/gen_web_css.rs`、
  `crates/whcode-web/frontend/styles.css`（哨兵区段）、`crates/whcode-web/src/assets.rs`（逐字节契约）。
- 终端消费：`crates/whcode-cui/src/format.rs`（`styled_emphasis`）、`crates/whcode-tui/src/lib.rs`
  （`emphasis_modifier`）。
- 门禁：`cargo test --workspace --skip extreme_scale`；`whcode-xtask frontend-budget`。
