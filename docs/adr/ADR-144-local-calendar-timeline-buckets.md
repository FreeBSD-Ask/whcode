# ADR-144：展示层本地日历与时间线分桶——为 `time` 启用 `local-offset`

- **状态**：已批准（2026-12-28 用户决策，回答 z.M.086 的本地时区实现方案）
- **来源**：`docs/matrices/ui-surface-registry.toml` z.M.086 任务时间线分组（部分）；
  上游 `local/zcode-src/packages/ui/src/project-sidebar/timelineDates.ts`
  （commit 82a618d4，只读）与 `docs/ui/sidebar-task-timeline-groups.md`；
  既有 ADR-129（PDF 页数判定排除 chrono／rayon 全局线程池）
- **责任人**：`whcode-app`（日历与时间线分桶纯函数）维护者
- **退出条件**：出现必须不依赖系统本地时区的展示需求（如服务端排序一致化）；
  或 `time` 依赖变更；或用户撤销本次本地日历语义

## 1. 背景与矛盾

z.M.086 要求侧栏时间线按**本地日历**分九级阶梯（今天／昨天／2 天前／3 天前／
本周／上周／本月／上月／更早），自然周起点按 UI 语言决定（en／ja／ko／pt-BR／
id-ID／hi 从周日起，其余从周一起）。本仓约束：

- 自有 Rust 代码禁 `unsafe`（NFR-215），std 不提供本地时区；
- ADR-129 刻意排除 `chrono`／`rayon` 全局线程池，`Cargo.lock` 中二者仅以
  第三方传递形式存在；
- 不得新增第三个时间库。

矛盾：本地日历语义（含夏令时，上游明示“23／25 小时的一天不能按毫秒差取整”）
需要一个能读系统时区的实现，而实现只能落在既有 `time` 依赖上。

## 2. 决策

为 `whcode-app` 既有依赖 `time = 0.3.55` 增特性 `local-offset`
（保持 `default-features = false`，仍不引 chrono）。新增
`whcode-app::calendar` 模块：

- `TimelineBucket`（九级阶梯枚举）与稳定键 `today`／`yesterday`／`daysAgo:N`／
  `thisWeek`／`lastWeek`／`thisMonth`／`lastMonth`／`older`；
- `timeline_bucket(timestamp_ms, now_ms, week_starts_on_sunday)` 与纯函数核心
  `timeline_bucket_with`（偏移按每个时间戳各自求值，测试可注入固定偏移，
  夏令时差异有界覆盖）；
- `local_day_number`（本地日历日序号）；`now_ms` 由调用方注入，模块只读、
  不读时钟、不落库。

GUI `sidebar` 复用：`week_starts_on_sunday(locale)` 按上游闭集映射
en／ja／ko／pt-BR／id-ID／hi 从周日起，其余从周一起；组顺序按阶梯 rank
稳定（输入顺序无关），组内保留原索引。

## 3. 已知限制与失效条件

- **已知限制**：本地偏移取不到（系统时区不可用或时间戳越界）时显式回退 UTC，
  不 panic；Unix 上 `local-offset` 的 soundness 依赖进程内不并发改 `TZ`
  （本仓无此路径；Windows 走 GetTimeZoneInformation，无此问题）；
  周起点按 UI 语言而非任务所属地区，与上游同口径。
- **失效条件**：`time` 升级或特性变化使 `local-offset` 不可用；出现必须
  不依赖系统本地时区的展示需求；审计要求展示语义与本地时区解耦。
- **复审触发**：`Cargo.lock` 中 `time` 版本或特性变化；上游时间线分组
  规范变更（周起点规则、阶梯层数）；z.M.086 复审条件触发。

## 4. 代价与承担者

- **代价**：`local-offset` 特性引入平台时区读取路径（Windows 经 windows-sys，
  已在锁文件；Unix 经 libc，已在锁文件），不新增外部工具或进程；
- **承担者**：`whcode-app`（日历与分桶纯函数）、`whcode-gui`（侧栏分组消费）；
- **正负和解**：正面＝九级阶梯与 locale 周规则可判定、可测、不破零 unsafe 与
  ADR-129；负面＝展示层依赖系统时区，跨端展示在 UTC 环境会偏移；和解理由
  ＝回退路径显式、纯函数可注入偏移测试，且周起点规则按 UI 语言（上游同口径）。

## 5. 与现行铁律的关系

本 ADR **不修订** ADR-129（仍不引 chrono／rayon 全局线程池）、NFR-215（零
`unsafe`，`time` 的 `local-offset` 是第三方库内部实现）、ADR-141（LLVM 原生
工具链）；z.M.086 矩阵行在本 ADR 落地后改“已对齐”。
