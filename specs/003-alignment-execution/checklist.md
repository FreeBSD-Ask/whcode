# 验收清单：剩余对齐分组执行（003-alignment-execution）

- **账本约定**：本清单是组级验收视图，**不替代**主账本
  `specs/001-whcode-harness/checklist.md`。主账本 Check 511—531 才是勾选与计数的唯一来源；
  本文件只回答“组是否达到合并条件”，并把证据锚点指回主账本与提交记录。
- **判定纪律**：任一判据未满足即该组不得合并；未取得证据写“未取得”，不得勾选。

## C-G1 投影事实源收尾（主账本 T439／Check 511）

- [x] 前端消费投影行（快照／resume／delta），无 JS 历史仍可读；
- [x] 迟到帧不覆盖、gap／epoch 触发重同步有测试；
- [x] 无 `TurnFinished` 时 UI 不显示完成（负极性端到端）；
- [x] GUI 无 WebView／HTML 套壳；投影协议冻结面未改语义；
- [x] 前端预算（JS／CSS／DOM）通过。

证据：`crates/whcode-web/frontend/*` 改动、投影路由与前端用例、预算输出、主账本进度行。

## C-G2 工作台组织态与分屏（主账本 T442 剩余／T443，Check 514／515）

- [x] 未读、草稿有迁移（0020+）、读取与撤销、写入审计；
- [x] 文件变更摘要与通知路由有界且失败显式；
- [x] Web 写面仅服务 Web 产品，语义与 GUI 一致或登记差异；
- [x] 分屏 1—4 pane、布局恢复、焦点唯一、连接复用、关闭 pane 不停止会话；
- [x] GUI 全程 iced 原生；大量数据分页有界。

证据：store 迁移与测试、app 命令与审计、gui 布局测试、web 路由测试、矩阵行。

## C-G3 设置与预览（主账本 T445 剩余／T446 剩余，Check 517／518）

- [x] 设置项默认可见、可改、可撤销、可持久化：主题六套即时切换＋恢复默认，`ui.json`
  （版本 1、16 KiB、原子替换、损坏显式报错）持久化；字体／供应商只读展示；字号与
  插件／Hook 设置面缺口已登记（Check 517 保持 missing）。
- [x] 用量只读有界、无正文与凭据：`usage_anchor` 实测 token／字符比；配额无供应商
  数据源，登记“未取得”，不伪造数值。
- [x] 预览类型白名单、路径与大小边界、超限与越界显式拒绝：`whcode_app::preview`
  统一 GUI／Web 口径（扩展名白名单、canonicalize 根内校验、256 KiB、NUL／非 UTF-8），
  Web `GET /api/preview` 含越界／未知类型／未注入根拒绝路径。
- [x] 内联 diff 可折叠且脱敏；桌面端无 WebView：GUI `view.diff` 默认折叠长上下文、
  可展开，行文本二次脱敏（Bearer／`sk-`／`key=` 等）；iced 原生渲染，二进制委托系统
  默认应用打开；工具卡内联 diff 缺口已登记。
- [x] 双端同语义或矩阵“有意差异”：矩阵新增“双端设置语义”与“内嵌浏览器预览”两条
  有意差异行；预览口径经 `app::preview` 同源，二进制差异登记在系统打开方案。

证据：gui 67/67（含折叠、脱敏、二进制预览各 1 条）、bin `ui_settings` 2/2、
app preview 4/4、web preview 路由 1/1、platform open 1/1；矩阵行（内联 diff／文件
预览／用量与配额／设置页全量／双端设置语义）；主账本 T445／T446 第三批与第二批进度
行；提交 `7729a20`（代码与 i18n）、`247d266`（G3 账本行随并行提交带入）。
未取得：字号、插件／Hook 设置面、供应商能力徽标、配额数据源、markdown／mermaid
与应用内图片渲染、工具卡内联 diff、Web diff 折叠同语义（Web 目前只读 `/api/diff`
平铺）——Check 517／518 保持 missing。

## C-G4 能力面与并发（主账本 T447—T455，Check 519—527）

- [x] T447—T454 每项有正反用例、默认关闭、可撤销、有界；
- [x] 敏感能力（技能／Hook／供应商／多模态）未信任不执行、凭据不入日志与事件；
- [ ] T455 并发面附设计档案、同夹具前后测量与回退验证；
  - 2026-12-08 补证（`artifacts/concurrency-t455-2026-12-08.md`）：设计档案已有
    （`docs/analysis/concurrency-executor-2026-11-30.md` §11、`concurrency-closeout-2026-12-03.md` §4）；
    同夹具 48 目录×100 文件、11 轮样本（每样本 3 轮累加），serial p50＝19 ms、bounded p50＝7 ms
    （中位比约 2.7×），11／11 轮 bounded < serial；回退分支（门限 1，调用线程内执行）在全部轮次
    运行且分片数与索引顺序一致，`whcode-runtime` 54 项单元测试通过。
  - 缺口（保持未勾）：p95／p99 未取得（11 样本、毫秒截断）；RSS／线程／句柄／CPU 未取得；
    端到端回退（经公共 API 强制门限 1 做逐路径差分）未验证，因 `io_gate` 上限为编译期常量、
    无注入点，且本次不授权改代码。退出条件：专用高分辨率测量夹具（每路径 ≥100 样本）或
    Windows perf 通道覆盖该面；测试专用门限注入后重跑同夹具差分。
- [x] 新增依赖或跨层调用均有 ADR；
- [x] 共享注册表只追加，未重排既有条目。

证据：各组测试与失败路径、并发档案与测量、ADR、矩阵行。

## C-G5 收尾（主账本 T456／T457 剩余／T459，Check 531）

- [x] `cargo test --workspace`、`fmt`、`clippy -D warnings` 全绿；
- [x] `docs-style`、`traceability`、`counts`、`eol`、`i18n-po --check` 全绿；
- [x] `coherence end --strict` 无未登记反例；
- [x] CI 与 Code Scanning 证据回填或标“阻塞”（不得本地冒充 CI）；
- [x] 主账本计数声明与实际一致；矩阵无未登记差距；
- [x] 任务书状态改为“已完成”；剩余条目勾选或登记缺口；
- [x] Python 执行路径清零或按策略登记缺口；
- [x] 源代码与注释零 `zcode` 字样（2026-12-03 用户指令；`rg -ni "zcode" crates tests` 零命中，
      大小写按原样改 `whcode`／`WHCode`／`WHCODE`，行为不变）；**暂不执行**，仅登记。

证据：全量门禁输出、CI run 链接或阻塞说明、`counts`／`traceability` 输出、矩阵、Check 531。

## 完成声明

五个组全部通过上述判据后，在 `taskbook.md` 标注“已完成（日期）”，并在主账本勾选
T459／Check 531；本清单只作为附属证据索引。
