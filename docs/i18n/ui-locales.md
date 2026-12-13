# 界面语言集与归并规则（FR-848／T478）

- **状态**：已实现（2026-12-14）。内建目录十六套：既有十三套加 pt-BR、id-ID、tr-TR，
  与上游 ZCode 4.2 的十套全部对应（并保留繁体中文、阿拉伯语、乌尔都语、孟加拉语、
  法语、德语）。
- **上游依据**：ZCode `82a618d4` 的界面语言集（zh-CN、en-US、ja-JP、ko-KR、es-ES、pt-BR、
  ru-RU、id-ID、hi-IN、tr-TR 十套）。WHCode 在既有十三套之上并入上游新增语言，是超集
  而不是缩减。

## 1. 当前内建目录

`whcode_domain::i18n::BUILTIN_LOCALES`（顺序即界面展示顺序）：

`zh-CN`、`zh-TW`、`en`、`ja`、`ko`、`ru`、`fr`、`es`、`de`、`ar`、`hi`、`ur`、`bn`、
`pt-BR`、`id-ID`、`tr-TR`。

阿拉伯语与乌尔都语为 RTL；其余为 LTR。每套目录必须与英语键集、占位符集合完全一致
（契约测试 `all_catalogs_define_the_same_keys`），PO 源文件由
`whcode-xtask i18n-po` 从 properties 同源派生。

## 2. 归并规则

系统语言或显式语言标签经 `normalize_locale` 归一：

| 输入 | 结果 | 理由 |
|---|---|---|
| `zh-TW`／`zh-HK`／`zh-MO`／`zh-Hant` | `zh-TW` | 按文字系统区分简繁 |
| 其余 `zh-*` | `zh-CN` | 简体默认 |
| `pt-BR`／`pt_br` | `pt-BR` | 上游只提供巴西区域 |
| 其它 `pt-*`（如 `pt-PT`） | `en` | 上游规则：非巴西区域归英语 |
| `id*` | `id-ID` | 上游印尼语标签 |
| `tr*` | `tr-TR` | 上游土耳其语标签 |
| 其它 | 主语言子标签，未内建则 `en` | 不返回键名 |

## 3. 证据

- 契约测试 `all_catalogs_define_the_same_keys`：十六套键集与占位符集合一致。
- 契约测试 `po_catalogs_match_properties`：PO 与 properties 同源。
- `locale_tags_normalize_to_builtin_catalogs`：`pt-BR`／`pt-PT`／`id`／`tr` 等归并分支。
- `rtl_locales_cover_arabic_and_urdu_only`：阿拉伯语与乌尔都语 RTL 判定不回退。
- `cargo run -p whcode-dev --bin whcode-xtask -- i18n-po --check` 通过。

## 4. 复审触发

| 触发 | 命令 | 判定 |
|---|---|---|
| 目录清单单一事实源 | `git grep -n 'BUILTIN_LOCALES' crates/whcode-domain/src` | 消失或出现第二份清单即复审 |
| 葡萄牙语区域规则 | `git grep -n 'pt-BR' crates/whcode-domain/src/i18n.rs` | 规则消失即复审 |
| PO 与 properties 同步 | `cargo run -p whcode-dev --bin whcode-xtask -- i18n-po --check` | 失败即复审 |
