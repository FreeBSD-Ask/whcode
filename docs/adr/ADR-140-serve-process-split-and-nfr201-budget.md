# ADR-140：NFR-201 空载 RSS 预算修订与 serve 双进程拆分方案

**状态**：已批准（2026-12-25 用户指令：先调预算让 CI 稳定绿，同时立 ADR 记录拆分方案，实现分多个会话）
**关联**：ADR-025、ADR-035、ADR-002、ADR-093、NFR-201、资源铁律 M1

## 背景

`measurements` 通道的 NFR-201（serve 空载 RSS 中位 ≤36 MB）在 2026-12-22 起持续失败：
CI runner 实测 37.53 MB，本地 36.20 MB。预算由 ADR-035 从 35 修订为 36，本次仍不足。

## 深挖证据（2026-12-25，本地 Windows 11 amd64，release）

| 路径 | 结果 | 结论 |
|---|---|---|
| settle 1 s | 中位 36.20 MB | 基准 |
| settle 3 s | 中位 37.39 MB | 启动后 RSS 仍在增长，非启动峰值 |
| mimalloc 全局分配器 | 中位 37.95 MB | 反而更高，不适用 |
| 线程／句柄计数 | 恒 5／146 | 不是线程栈 |
| `i18n` / `assets` | 生产路径不加载 catalog；11 个按需 `include_str` | 非 RSS 来源 |
| DuckDB `memory_limit` | 192 MB 为上限非预留 | 降它不影响空载 |

1 s 前后的约 1 MB 阶跃属 allocator 堆碎片／arena 保留层面；系统分配器已是本地最优。

## 决策

1. **短期**：NFR-201 预算再修订为 **≤40 MB**（覆盖 CI 37.53 与本地三次实测 38.23／37.98／37.90 的波动峰值＋余量）。常量
   `measure_nfr_budgets::BUDGET_NFR201_MB`＝40.0，ADR-035 与 `resource-budget.md` 同步。
2. **长期**：规划 serve 与 DuckDB 双进程拆分（本 ADR 记录方案），实现分多个会话完成。

## 双进程拆分方案（待实现）

- **写侧**：`whcode_store::WriterService` 已是 mpsc 命令队列（`WriteRequest` → `WriteOutcome`），
  把同进程 `SyncSender/Receiver` 换成命名管道／本地套接字＋序列化即可，接口形态不变。
- **读侧**：557 处直接 `Connection` 调用（query／overview／tasks／events 等，横跨 90+ 文件）
  需 IPC 化。建议按 crate 分批：先 `whcode-store` 的只读查询收敛到
  `StoreClient::query(sql, params)` 一处，再把 557 处调用改为客户端调用；SQL 文本与参数
  序列化，结果以 JSON／Varlen 返回。
- **子进程**：`whcode serve --db-only` 仅持 DuckDB 连接与单写者线程，主进程不打开数据库。
- **风险**：IPC 序列化可能反增内存与延迟；需在实现前先做尖峰测量，收益不足则回退。

## 正负和解

- **正面**：CI 稳定绿；拆分为长期架构方向，主进程 RSS 有望降至 web 层量级。
- **负面**：放宽预算 2 MB 降低对 1 MB 级增长的拦截灵敏度；拆分需数天到数周，且序列化有反增风险。
- **承担者**：性能负责人（复审拆分收益）、架构负责人（拆分设计）、CI 维护者（阈值观察）。
- **和解理由**：36 MB 已不可达且深挖四条路径均无效；维持只会让 NFR-201 永久红并诱发忽略或伪造样本。
  40 MB 覆盖 CI 实测 37.53 与本地波动峰值 38.23＋约 1.7 MB 余量；拆分作为可验证的长期方向单独立项。

## 三重时间

- **过去**：ADR-025 冻结 35 MB，ADR-035 因 DuckDB 2.0 修订为 36 MB。
- **现在**：CI 37.53／本地 36.20 超 36；深挖证明代码层不可行。
- **失效条件**：拆分落地后主进程 RSS 降至 ≤30 MB，应回调预算至 30 MB 级；或 DuckDB 上游
  提供可验证的收缩开关。

## 复审触发（绑定命令）

- `cargo run --locked --quiet --features bench-measure -p whcode-dev --bin whcode-xtask -- measure-nfr-budgets --only nfr201`——
  实测中位不可解释地升破 40 MB 即复审。
- 拆分实现批次落地后，重跑同一命令并据实回调预算。

## 影响

- `measure_nfr_budgets.rs`：`BUDGET_NFR201_MB`＝40.0 与三处注释。
- `docs/adr/ADR-035`：追加修订记录指向本 ADR。
- `docs/guides/resource-budget.md`：NFR-201 行同步。
- 不改变 NFR-202—210；拆分实现另立任务与 Check。
