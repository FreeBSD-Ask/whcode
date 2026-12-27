//! # WebSocket 事件广播（Check 199/209、FR-603 事件推送、T094 收口）
//!
//! 工作区级事件流的**纯逻辑层**：订阅者表、有界出站队列与增量拉取封装。连接管理
//! （socket 读写、握手、帧泵）属装配根 `whcode-bin::serve`；本模块只回答
//! “哪个订阅者还欠哪些帧”，不持有 socket——与 [`crate::ws`] 的字节变换边界一致。
//!
//! ## 广播语义（v1）
//! 工作区级全量广播，不分会话订阅（`subscribe(session)` 属未来任务，本注释即声明）。
//! 帧载荷为单条事件的 JSON（字段与 `/api/events` 导出一致）；脱敏级别取
//! [`TraceLevel::default`]（`redacted`，FR-205 安全优先默认）。显式边界（非静默）：
//! `session_id` 为 NULL 的事件不经会话枚举导出，v1 不广播——正式写路径均携带会话
//! 归属，此类事件当前不存在。
//!
//! ## 投影通道（T439／FR-810）
//! 事件广播之外另有投影帧：每订阅者记录 `(session, epoch, seq)` 水位；增量帧只发给
//! 水位与该帧严丝合缝的订阅者（对不上者由客户端 `projection.resync` 收口）。每订阅者
//! 水位条数 ≤ [`MAX_PROJECTION_SESSIONS_PER_CLIENT`]，重同步请求每订阅者只保留一条。
//! 成本：每次增量扇出 O(订阅者数)，投影重算在装配根按受影响会话数上界执行。
//!
//! ## 并发设计档案（ADR-015 口径）
//! - **选型**：单线程所有权。`BroadcastState` 只在 serve 单循环线程内访问，无内部
//!   锁、不要求 `Sync`、零新增线程（NFR-211：不得为每连接新增常驻线程）。
//! - **正**：无锁竞争与调度抖动；每客户端出站 ≤ [`MAX_QUEUED_FRAMES`] 帧、订阅者
//!   ≤ [`MAX_WS_CLIENTS`]，内存上界可静态推导（有界容器，NFR-215）。
//! - **负（承担者：广播尾延迟与单核 CPU）**：一次广播成本 O(订阅者数) × O(帧数)，
//!   worst-case ≈ 32 × 64 = 2 048 次入队/批；广播延迟下界 = 事件轮询周期（200 ms）；
//!   吞吐上限 = [`POLL_BATCH_FRAMES`] × 轮询频率 = 320 事件/秒。
//! - **失效条件**：事件产生速率持续超过 320 事件/秒（尾延迟线性增长）、订阅者接近
//!   上限、或单帧接近 1 MiB 时单核成为瓶颈；实测出现该瓶颈时不再适配本设计。
//! - **回退路径**：本模块为纯逻辑，另立 ADR 评估线程池/async 运行时后，可在不动
//!   协议字节变换（[`crate::ws`]）与安全判定（[`crate::security`]）的前提下替换
//!   并发模型——当前无测量证据支持其内存与调度成本，不做原型先行（NFR-216/217）。

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use duckdb::Connection;
use whcode_app::projection::ProjectionDelta;
use whcode_app::{Actor, Policy};
use whcode_domain::{TraceLevel, WhError};

use crate::security;
use crate::ws;

/// 每订阅者出站队列容量（帧数；有界容器，NFR-215）。
pub const MAX_QUEUED_FRAMES: usize = 64;

/// 订阅者上限：达到时新连接在握手后回 `1013 Try Again Later` 并断开（显式拒绝，不静默）。
pub const MAX_WS_CLIENTS: usize = 32;

/// 单次轮询对每个会话拉取的事件数上限（`events_export` 上限 1000 内取半，留批处理余量）。
pub const POLL_PAGE_LIMIT: usize = 500;

/// 单次轮询产出的广播帧数上限（= 每订阅者出站队列容量 [`MAX_QUEUED_FRAMES`]）。
///
/// 取等号是慢客户端判定的**公平性基础**：一批帧即使全部入队也不溢出任何队列——
/// 于是队列溢出当且仅当客户端在整个轮询周期（200 ms）内一帧未消费，即真慢。
/// 吞吐上限 = 批大小 × 轮询频率（64 × 5 = 320 事件/秒），更高速率时尾延迟线性
/// 增长（失效条件，见模块文档）。
pub const POLL_BATCH_FRAMES: usize = MAX_QUEUED_FRAMES;

/// 订阅者标识（服务端分配，进程内单调递增）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ClientId(u64);

/// 出站入队结果：队列已满时为 [`PushResult::Overflowed`]，调用方据此断开该客户端
/// （慢客户端策略：断开慢者，不停别人——Check 199）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushResult {
    /// 已入队。
    Queued,
    /// 队列已满，本帧被拒：该客户端消费速度跟不上广播速率。
    Overflowed,
}

/// 有界出站队列（每订阅者一个；容量 [`MAX_QUEUED_FRAMES`]）。
#[derive(Debug, Default)]
pub struct ClientQueue {
    frames: VecDeque<Vec<u8>>,
}

impl ClientQueue {
    /// 入队一帧；满时返回 [`PushResult::Overflowed`]（本帧不入队，也不挤掉旧帧——
    /// 部分丢帧会让订阅者错过事件且不自知，断开重连是唯一诚实语义）。
    pub fn push(&mut self, frame: Vec<u8>) -> PushResult {
        if self.frames.len() >= MAX_QUEUED_FRAMES {
            return PushResult::Overflowed;
        }
        self.frames.push_back(frame);
        PushResult::Queued
    }

    /// 出队一帧（写 socket 成功后调用方再取下一帧；PartialWrite 残余由调用方暂存）。
    pub fn pop(&mut self) -> Option<Vec<u8>> {
        self.frames.pop_front()
    }

    /// 当前积压帧数（诊断用）。
    #[must_use]
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// 是否无积压。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}

/// 每订阅者跟踪的投影会话数上限（有界；多标签页并行编辑也足以覆盖）。
pub const MAX_PROJECTION_SESSIONS_PER_CLIENT: usize = 8;

/// 每订阅者投影重同步的最小间隔：客户端每 tick 重复请求不得放大数据库查询
/// （窗口内的重复请求合并为一条待处理请求，窗口过后再处理）。
pub const RESYNC_MIN_INTERVAL: Duration = Duration::from_millis(200);

/// 客户端投影重同步请求（`{"type":"projection.resync","session":…,"epoch":…,"seq":…}`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionResyncRequest {
    /// 目标会话。
    pub session: String,
    /// 客户端持有的 epoch；缺失视为无 base。
    pub epoch: Option<String>,
    /// 客户端已应用水位；缺失视为无 base。
    pub seq: Option<u64>,
}

impl ProjectionResyncRequest {
    /// base 视图（epoch 与 seq 必须同时存在）。
    #[must_use]
    pub fn base(&self) -> Option<(&str, u64)> {
        match (&self.epoch, self.seq) {
            (Some(epoch), Some(seq)) => Some((epoch.as_str(), seq)),
            _ => None,
        }
    }
}

/// 每订阅者的投影水位（客户端已应用到哪一帧）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProjectionBase {
    session: String,
    epoch: String,
    seq: u64,
}

/// 单个订阅者：出站队列＋投影水位＋待处理 resync 请求。
#[derive(Debug, Default)]
struct Subscriber {
    queue: ClientQueue,
    projection: Vec<ProjectionBase>,
    pending_resync: Option<ProjectionResyncRequest>,
    /// 上次处理 resync 的时刻（节流窗口；见 [`RESYNC_MIN_INTERVAL`]）。
    last_resync: Option<Instant>,
}

/// 订阅者表与广播状态（单线程所有权，见模块文档并发设计档案）。
#[derive(Debug, Default)]
pub struct BroadcastState {
    next_id: u64,
    subscribers: HashMap<ClientId, Subscriber>,
}

impl BroadcastState {
    /// 空状态（无订阅者）。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册订阅者，分配新 id；达到 [`MAX_WS_CLIENTS`] 时显式拒绝
    /// （调用方回 1013 后断开，不得静默丢弃连接）。
    ///
    /// # Errors
    ///
    /// 订阅者已达 [`MAX_WS_CLIENTS`] 时返回 `invalid_state`。
    pub fn register(&mut self) -> Result<ClientId, WhError> {
        if self.subscribers.len() >= MAX_WS_CLIENTS {
            return Err(WhError::invalid_state(format!(
                "WebSocket 订阅者已达上限 {MAX_WS_CLIENTS}（回 1013 Try Again Later，RFC 6455 §7.4.1）"
            )));
        }
        let id = ClientId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        self.subscribers.insert(id, Subscriber::default());
        Ok(id)
    }

    /// 注销订阅者（幂等：不存在的 id 返回 `false`，不报错——重复断开安全）。
    pub fn unregister(&mut self, id: ClientId) -> bool {
        self.subscribers.remove(&id).is_some()
    }

    /// 取订阅者出站队列（服务循环写 socket 时逐帧弹出）。
    pub fn queue_mut(&mut self, id: ClientId) -> Option<&mut ClientQueue> {
        self.subscribers
            .get_mut(&id)
            .map(|subscriber| &mut subscriber.queue)
    }

    /// 当前订阅者数。
    #[must_use]
    pub fn subscriber_count(&self) -> usize {
        self.subscribers.len()
    }

    /// 当前订阅者 id（升序；服务循环逐订阅者处理 resync 时用，避免借用冲突）。
    #[must_use]
    pub fn subscriber_ids(&self) -> Vec<ClientId> {
        let mut ids: Vec<ClientId> = self.subscribers.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// 慢客户端报告：出站积压达到队列容量一半即计入（诊断用；断开决策由
    /// [`BroadcastState::broadcast_frame`] 返回的 Overflowed 驱动）。
    #[must_use]
    pub fn slow_clients(&self) -> Vec<ClientId> {
        let threshold = MAX_QUEUED_FRAMES / 2;
        let mut slow: Vec<ClientId> = self
            .subscribers
            .iter()
            .filter(|(_, subscriber)| subscriber.queue.len() >= threshold)
            .map(|(id, _)| *id)
            .collect();
        slow.sort_unstable();
        slow
    }

    /// 广播一条文本：超 [`security::MAX_MESSAGE_BYTES`] 的单条消息拒绝（不拆帧、
    /// 不截断）；返回因队列满而溢出的订阅者（调用方断开——Check 209）。
    ///
    /// # Errors
    ///
    /// 载荷超过 [`security::MAX_MESSAGE_BYTES`] 时返回 `invalid_state`。
    pub fn broadcast_text(&mut self, payload: &str) -> Result<Vec<ClientId>, WhError> {
        security::check_message_size(payload.len())?;
        let frame = ws::encode_text_frame(payload.as_bytes());
        Ok(self.broadcast_frame(frame))
    }

    /// 广播一帧已编码数据（服务循环用：[`poll_events`] 返回的帧直接分发）；
    /// 返回溢出的订阅者 id（升序，确定性便于测试）。
    pub fn broadcast_frame(&mut self, frame: Vec<u8>) -> Vec<ClientId> {
        let mut overflowed = Vec::new();
        for (id, subscriber) in self.subscribers.iter_mut() {
            if subscriber.queue.push(frame.clone()) == PushResult::Overflowed {
                overflowed.push(*id);
            }
        }
        overflowed.sort_unstable();
        overflowed
    }

    /// 登记一次投影重同步请求（每订阅者只保留最新一条：慢客户端重复请求不排队）。
    /// 订阅者不存在时返回 `false`（连接已断开，调用方忽略）。
    pub fn request_resync(&mut self, id: ClientId, request: ProjectionResyncRequest) -> bool {
        match self.subscribers.get_mut(&id) {
            Some(subscriber) => {
                subscriber.pending_resync = Some(request);
                true
            }
            None => false,
        }
    }

    /// 取出待处理的 resync 请求（取出即消费；保证每 tick 至多处理一次）。
    ///
    /// 受 [`RESYNC_MIN_INTERVAL`] 节流：窗口内的重复请求不取出（合并保留），
    /// 避免客户端每 tick 请求即每 tick 触发一次投影查询。
    pub fn take_resync(&mut self, id: ClientId) -> Option<ProjectionResyncRequest> {
        let subscriber = self.subscribers.get_mut(&id)?;
        if subscriber.pending_resync.is_none()
            || subscriber
                .last_resync
                .is_some_and(|last| last.elapsed() < RESYNC_MIN_INTERVAL)
        {
            return None;
        }
        subscriber.last_resync = Some(Instant::now());
        subscriber.pending_resync.take()
    }

    /// 记录订阅者已应用到的投影水位（快照或 resume 回复后调用；有界：超限淘汰最早会话）。
    pub fn record_projection(&mut self, id: ClientId, session: &str, epoch: &str, seq: u64) {
        let Some(subscriber) = self.subscribers.get_mut(&id) else {
            return;
        };
        if let Some(base) = subscriber
            .projection
            .iter_mut()
            .find(|base| base.session == session)
        {
            base.epoch = epoch.to_string();
            base.seq = seq;
            return;
        }
        if subscriber.projection.len() >= MAX_PROJECTION_SESSIONS_PER_CLIENT {
            subscriber.projection.remove(0);
        }
        subscriber.projection.push(ProjectionBase {
            session: session.to_string(),
            epoch: epoch.to_string(),
            seq,
        });
    }

    /// 订阅者对某会话的投影水位（诊断与测试用）。
    #[must_use]
    pub fn projection_base(&self, id: ClientId, session: &str) -> Option<(&str, u64)> {
        self.subscribers.get(&id).and_then(|subscriber| {
            subscriber
                .projection
                .iter()
                .find(|base| base.session == session)
                .map(|base| (base.epoch.as_str(), base.seq))
        })
    }

    /// 向订阅者推送一条文本载荷（大小超限 / 队列溢出时返回 `Err`/`Ok(true)`——
    /// 溢出的连接由调用方断开，不静默丢帧）。
    ///
    /// # Errors
    ///
    /// 载荷超过 [`security::MAX_MESSAGE_BYTES`] 时返回 `invalid_state`。
    pub fn push_text(&mut self, id: ClientId, payload: &str) -> Result<bool, WhError> {
        security::check_message_size(payload.len())?;
        let frame = ws::encode_text_frame(payload.as_bytes());
        let Some(subscriber) = self.subscribers.get_mut(&id) else {
            return Ok(false);
        };
        Ok(subscriber.queue.push(frame) == PushResult::Overflowed)
    }

    /// 按订阅者水位广播投影增量：只发给 base 与该帧严丝合缝的订阅者
    /// （epoch 相同且 `base.seq == delta.from_seq`）；对不上者跳过——客户端下次
    /// resync 会拿到快照或 resume，不在服务端猜补。
    ///
    /// # Errors
    ///
    /// 序列化失败或载荷超过 [`security::MAX_MESSAGE_BYTES`] 时返回 `invalid_state`。
    pub fn broadcast_projection_delta(
        &mut self,
        session: &str,
        delta: &ProjectionDelta,
    ) -> Result<Vec<ClientId>, WhError> {
        let payload = serde_json::to_string(&serde_json::json!({
            "type": "projection.delta",
            "session": session,
            "epoch": delta.epoch,
            "from_seq": delta.from_seq,
            "to_seq": delta.to_seq,
            "ops": delta.ops,
        }))
        .map_err(|err| WhError::parse_error(format!("投影增量序列化失败：{err}")))?;
        security::check_message_size(payload.len())?;
        let frame = ws::encode_text_frame(payload.as_bytes());
        let mut overflowed = Vec::new();
        for (id, subscriber) in self.subscribers.iter_mut() {
            let Some(base) = subscriber
                .projection
                .iter_mut()
                .find(|base| base.session == session)
            else {
                continue;
            };
            if base.epoch != delta.epoch || base.seq != delta.from_seq {
                continue;
            }
            if subscriber.queue.push(frame.clone()) == PushResult::Overflowed {
                overflowed.push(*id);
                continue;
            }
            base.seq = delta.to_seq;
        }
        overflowed.sort_unstable();
        Ok(overflowed)
    }
}

/// 一次增量轮询结果。
#[derive(Debug)]
pub struct PollBatch {
    /// 已编码的服务端文本帧（按 `seq` 升序；空 = 无新事件，不广播）。
    pub frames: Vec<Vec<u8>>,
    /// 本批事件涉及的会话 ID（去重、升序；投影增量只对这些会话重算）。
    pub sessions: Vec<String>,
    /// 新游标（已消费到的最大 `seq`；调用方持久，下一轮作为 `after` 传入）。
    pub cursor: i64,
}

/// 增量拉取封装：工作区全部会话在 `after` 之后的事件 → 广播帧（转调
/// `whcode_app::events_export`，前端不触库，ADR-003/018；借用签名与之一致）。
///
/// 实现：先经 `build_snapshot().event_cursor`（工作区最大 `seq`，同一底层
/// `query::latest_seq`）做空闲短路——无新事件时不逐会话查询（空闲成本 = 一次会话
/// 列表 + 一次快照，而非 200 次导出）；有新事件时逐会话增量导出后按 `seq` 归并
/// （`seq` 工作区唯一且单调递增）。单帧超限（序列化后 > [`security::MAX_MESSAGE_BYTES`]）
/// **跳过并推进游标**（不拆帧、不截断；跳过经 stderr 显式留痕），游标仍前进避免
/// 死循环。单次轮询至多产出 [`POLL_BATCH_FRAMES`] 帧（= 出站队列容量，多余事件
/// 由游标下一轮继续），保证一批帧不会挤爆任何订阅者队列。
///
/// # Errors
///
/// 会话列表或事件导出失败时返回 [`WhError`]（游标未推进，调用方下一轮重试，不丢事件）。
pub fn poll_events(
    conn: &Connection,
    policy: &dyn Policy,
    actor: &Actor,
    after: i64,
) -> Result<PollBatch, WhError> {
    let sessions =
        whcode_app::list_sessions(conn, policy, actor, true, whcode_app::LIST_SESSIONS_LIMIT)?;
    if sessions.is_empty() {
        return Ok(PollBatch {
            frames: Vec::new(),
            sessions: Vec::new(),
            cursor: after,
        });
    }
    // 空闲短路；快照失败（如首个会话恰被删除）按“可能有新事件”处理——退化为全量
    // 逐会话查询。宁可多查不可漏：游标未推进前漏掉即永久丢失。
    let latest = match whcode_app::build_snapshot(conn, policy, actor, &sessions[0].id) {
        Ok(snapshot) => snapshot.event_cursor,
        Err(_) => i64::MAX,
    };
    if latest <= after {
        return Ok(PollBatch {
            frames: Vec::new(),
            sessions: Vec::new(),
            cursor: after,
        });
    }
    let mut rows = Vec::new();
    for session in &sessions {
        let export = whcode_app::events_export(
            conn,
            policy,
            actor,
            &session.id,
            after,
            POLL_PAGE_LIMIT,
            TraceLevel::default(),
        )?;
        rows.extend(export.events);
    }
    rows.sort_by_key(|row| row.seq);
    rows.dedup_by(|a, b| a.seq == b.seq);
    rows.truncate(POLL_BATCH_FRAMES);
    let mut frames = Vec::with_capacity(rows.len());
    let mut cursor = after;
    for row in &rows {
        cursor = row.seq;
        let payload = serde_json::to_string(row)
            .map_err(|err| WhError::parse_error(format!("事件 {} 序列化失败：{err}", row.id)))?;
        match security::check_message_size(payload.len()) {
            Ok(()) => frames.push(ws::encode_text_frame(payload.as_bytes())),
            Err(_) => whcode_domain::diagnostics::emit(
                "web",
                &format!(
                    "广播跳过超限事件 {}（{} 字节 > {}，不拆帧；游标仍推进）",
                    row.id,
                    payload.len(),
                    security::MAX_MESSAGE_BYTES
                ),
            ),
        }
    }
    let mut affected: Vec<String> = rows
        .iter()
        .filter_map(|row| row.session_id.clone())
        .collect();
    affected.sort();
    affected.dedup();
    Ok(PollBatch {
        frames,
        sessions: affected,
        cursor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_app::{DefaultPolicy, actor_with_all_capabilities};
    use whcode_domain::ErrorCode;

    /// 与本 crate 既有夹具一致（api.rs tests）：直接 include 迁移 SQL——
    /// web 层不得依赖 whcode-store（tests/contract/layering 门禁）。
    /// v16 起 MESSAGE_COLUMNS 引用工具链路列（T389），夹具必须与生产 schema 全量同构。
    const TEST_MIGRATIONS: &str = concat!(
        include_str!("../../whcode-store/migrations/0001_initial.sql"),
        include_str!("../../whcode-store/migrations/0002_event_trace_indexes.sql"),
        include_str!("../../whcode-store/migrations/0003_query_indexes.sql"),
        include_str!("../../whcode-store/migrations/0004_session_id_sequence.sql"),
        include_str!("../../whcode-store/migrations/0005_session_stage.sql"),
        include_str!("../../whcode-store/migrations/0006_events_variant.sql"),
        include_str!("../../whcode-store/migrations/0007_json_variant.sql"),
        include_str!("../../whcode-store/migrations/0008_usage_anchor.sql"),
        include_str!("../../whcode-store/migrations/0009_approval_rules.sql"),
        include_str!("../../whcode-store/migrations/0010_session_fork.sql"),
        include_str!("../../whcode-store/migrations/0011_file_preimages.sql"),
        include_str!("../../whcode-store/migrations/0012_findings.sql"),
        include_str!("../../whcode-store/migrations/0013_webhook_deliveries.sql"),
        include_str!("../../whcode-store/migrations/0014_learning_capture.sql"),
        include_str!("../../whcode-store/migrations/0015_coherence_runs.sql"),
        include_str!("../../whcode-store/migrations/0016_messages_tool_linkage.sql"),
        // v19（T442）：sessions.pinned；读取列包含该列，夹具必须同构。
        include_str!("../../whcode-store/migrations/0019_sessions_pinned.sql"),
        include_str!("../../whcode-store/migrations/0020_sessions_read_cursor.sql"),
        include_str!("../../whcode-store/migrations/0021_session_drafts.sql"),
        include_str!("../../whcode-store/migrations/0022_gui_layout.sql"),
        // v26（T466／FR-836）：sessions.cwd；读取列包含该列，夹具必须同构。
        include_str!("../../whcode-store/migrations/0026_session_cwd.sql"),
        include_str!("../../whcode-store/migrations/0027_events_client_id.sql"),
        // v50（z.A.005／FR-810）：Prompt Snapshot 表（删除会话路径要经过它）。
        include_str!("../../whcode-store/migrations/0050_session_prompt_snapshot.sql"),
        // v51（z.A.001／FR-810）：sessions.parent_session_id；会话查询读该列，夹具必须同构。
        include_str!("../../whcode-store/migrations/0051_session_parent.sql"),
        // v52（z.E.023／FR-816）：usage_anchor.cached_prompt_tokens（与 api.rs 夹具同构）。
        include_str!("../../whcode-store/migrations/0052_usage_anchor_cache.sql"),
        // v53（REC-006／005）：用量三事实视图（与 api.rs 夹具同构）。
        include_str!("../../whcode-store/migrations/0053_usage_facts.sql"),
    );

    fn migrated() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库");
        conn.execute_batch(TEST_MIGRATIONS).expect("迁移");
        conn
    }

    fn seed_session(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO sessions (id, title, created_at, last_active_at, model, archived, status)
             VALUES (?, '广播测试', current_timestamp, current_timestamp, NULL, FALSE, 'active')",
            [id],
        )
        .expect("创建会话");
    }

    fn seed_event(conn: &Connection, session_id: &str, seq: i64, payload: &str) {
        conn.execute(
            "INSERT INTO events (seq, id, session_id, task_id, request_id, tool_call_id,
                                 kind, payload_json, ts, persistence_level)
             VALUES (?, ?, ?, NULL, NULL, NULL, 'StreamingChunk', CAST(? AS JSON)::VARIANT, current_timestamp, 'redacted')",
            duckdb::params![seq, format!("E-{seq}"), session_id, payload],
        )
        .expect("插入事件");
    }

    /// 服务端帧不掩码：剥掉帧头取载荷（测试断言用）。
    fn frame_payload(frame: &[u8]) -> &[u8] {
        let header_len = match (frame[1] & 0x7F) as usize {
            126 => 4,
            127 => 10,
            _ => 2,
        };
        &frame[header_len..]
    }

    #[test]
    fn register_and_unregister_are_idempotent_and_bounded() {
        let mut state = BroadcastState::new();
        let first = state.register().expect("注册");
        let second = state.register().expect("注册");
        assert_ne!(first, second, "id 单调不重复");
        assert!(state.unregister(first), "注销已注册 id");
        assert!(!state.unregister(first), "重复注销幂等（不报错）");
        assert_eq!(state.subscriber_count(), 1);
        // 注册至上限后，第 33 个必须显式拒绝（不静默）。
        while state.subscriber_count() < MAX_WS_CLIENTS {
            state.register().expect("上限内注册");
        }
        let err = state.register().expect_err("超上限必须显式拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            err.to_string().contains("1013"),
            "错误须指出 1013 语义：{err}"
        );
        assert_eq!(state.subscriber_count(), MAX_WS_CLIENTS);
    }

    /// 慢客户端策略：断开慢者，不停别人（Check 199 的逻辑层证据）。
    #[test]
    fn overflowing_queue_disconnects_only_the_slow_client() {
        let mut state = BroadcastState::new();
        let fast = state.register().expect("注册");
        let slow = state.register().expect("注册");
        // 模拟服务循环：fast 每帧后即被写空（正常读），slow 从不消费。
        let mut overflowed_total = Vec::new();
        for seq in 0..(MAX_QUEUED_FRAMES + 1) {
            overflowed_total.extend(
                state
                    .broadcast_text(&format!(r#"{{"seq":{seq}}}"#))
                    .expect("载荷合法"),
            );
            let queue = state.queue_mut(fast).expect("fast 在册");
            while queue.pop().is_some() {}
        }
        assert_eq!(overflowed_total, vec![slow], "只有从不消费的 slow 溢出");
        assert!(state.queue_mut(fast).expect("fast 在册").is_empty());
        assert_eq!(
            state.queue_mut(slow).expect("slow 在册").len(),
            MAX_QUEUED_FRAMES,
            "slow 队列停在容量上限（第 65 帧被拒）"
        );
    }

    #[test]
    fn oversized_broadcast_text_is_rejected_without_queueing() {
        let mut state = BroadcastState::new();
        let id = state.register().expect("注册");
        let payload = "x".repeat(security::MAX_MESSAGE_BYTES + 1);
        let err = state.broadcast_text(&payload).expect_err("超限必须拒绝");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert!(
            state.queue_mut(id).expect("在册").is_empty(),
            "拒绝时不得入队（不拆帧、不截断）"
        );
        // 恰好等于上限：允许（与 check_message_size 语义一致）。
        let exact = "y".repeat(security::MAX_MESSAGE_BYTES);
        assert!(state.broadcast_text(&exact).expect("上限内").is_empty());
        assert_eq!(state.queue_mut(id).expect("在册").len(), 1);
    }

    #[test]
    fn slow_clients_report_at_half_capacity() {
        let mut state = BroadcastState::new();
        let id = state.register().expect("注册");
        for seq in 0..(MAX_QUEUED_FRAMES / 2 - 1) {
            state
                .broadcast_text(&format!(r#"{{"seq":{seq}}}"#))
                .expect("载荷合法");
        }
        assert!(state.slow_clients().is_empty(), "未达容量一半不算慢");
        state.broadcast_text(r#"{"seq":99}"#).expect("载荷合法");
        assert_eq!(state.slow_clients(), vec![id], "达到容量一半即报告");
        let queue = state.queue_mut(id).expect("在册");
        while queue.pop().is_some() {}
        assert!(state.slow_clients().is_empty(), "清空后不再报告");
    }

    #[test]
    fn broadcast_with_no_subscribers_is_a_noop() {
        let mut state = BroadcastState::new();
        assert!(
            state
                .broadcast_text(r#"{"seq":1}"#)
                .expect("载荷合法")
                .is_empty()
        );
        let id = state.register().expect("注册");
        assert!(state.unregister(id));
        assert!(
            state
                .broadcast_text(r#"{"seq":2}"#)
                .expect("载荷合法")
                .is_empty()
        );
    }

    #[test]
    fn poll_events_empty_batch_does_not_broadcast() {
        let conn = migrated();
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        // 空工作区：空批，游标不动。
        let batch = poll_events(&conn, &policy, &actor, 7).expect("轮询");
        assert!(batch.frames.is_empty());
        assert_eq!(batch.cursor, 7);
        // 有会话无事件：同样空批。
        seed_session(&conn, "S-1");
        let batch = poll_events(&conn, &policy, &actor, 0).expect("轮询");
        assert!(batch.frames.is_empty());
        assert_eq!(batch.cursor, 0);
        // 游标已到工作区最大 seq：不重复广播旧事件。
        seed_event(&conn, "S-1", 1, r#"{"n":1}"#);
        seed_event(&conn, "S-1", 2, r#"{"n":2}"#);
        let batch = poll_events(&conn, &policy, &actor, 2).expect("轮询");
        assert!(batch.frames.is_empty(), "游标之后无事件不得广播");
        assert_eq!(batch.cursor, 2);
    }

    #[test]
    fn poll_events_orders_frames_by_seq_and_advances_cursor() {
        let conn = migrated();
        seed_session(&conn, "S-1");
        seed_session(&conn, "S-2");
        // 跨会话插入：seq 是工作区唯一序号，归并后必须升序不重复。
        seed_event(&conn, "S-1", 1, r#"{"n":1}"#);
        seed_event(&conn, "S-2", 2, r#"{"n":2}"#);
        seed_event(&conn, "S-1", 3, r#"{"n":3}"#);
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let batch = poll_events(&conn, &policy, &actor, 0).expect("轮询");
        assert_eq!(batch.frames.len(), 3);
        let seqs: Vec<i64> = batch
            .frames
            .iter()
            .map(|frame| {
                let event: serde_json::Value =
                    serde_json::from_slice(frame_payload(frame)).expect("帧载荷为 JSON");
                event["seq"].as_i64().expect("seq 字段")
            })
            .collect();
        assert_eq!(seqs, vec![1, 2, 3], "跨会话按工作区 seq 升序");
        assert_eq!(batch.cursor, 3);
        // 续传：游标之后只有新事件，不重复。
        seed_event(&conn, "S-1", 4, r#"{"n":4}"#);
        let batch = poll_events(&conn, &policy, &actor, batch.cursor).expect("续传");
        assert_eq!(batch.frames.len(), 1);
        assert_eq!(batch.cursor, 4);
    }

    #[test]
    fn poll_events_skips_oversized_event_and_advances_cursor() {
        let conn = migrated();
        seed_session(&conn, "S-1");
        let big = format!(r#"{{"pad":"{}"}}"#, "x".repeat(security::MAX_MESSAGE_BYTES));
        seed_event(&conn, "S-1", 1, &big);
        seed_event(&conn, "S-1", 2, r#"{"n":2}"#);
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let batch = poll_events(&conn, &policy, &actor, 0).expect("轮询");
        assert_eq!(batch.frames.len(), 1, "超限帧被跳过（不拆帧）");
        assert_eq!(batch.cursor, 2, "游标仍越过超限事件，避免死循环");
    }

    /// T439：轮询批次带受影响会话（投影增量只重算这些会话）。
    #[test]
    fn poll_batch_reports_affected_sessions() {
        let conn = migrated();
        seed_session(&conn, "S-1");
        seed_session(&conn, "S-2");
        seed_event(&conn, "S-1", 1, r#"{"n":1}"#);
        seed_event(&conn, "S-2", 2, r#"{"n":2}"#);
        seed_event(&conn, "S-1", 3, r#"{"n":3}"#);
        let policy = DefaultPolicy;
        let actor = actor_with_all_capabilities("tester");
        let batch = poll_events(&conn, &policy, &actor, 0).expect("轮询");
        assert_eq!(batch.sessions, vec!["S-1".to_string(), "S-2".to_string()]);
        // 无新事件时为空（不触发投影重算）。
        let batch = poll_events(&conn, &policy, &actor, batch.cursor).expect("轮询");
        assert!(batch.sessions.is_empty());
    }

    /// T439：resync 请求每订阅者只保留最新一条；取出即消费。
    #[test]
    fn resync_requests_are_per_client_and_replaced() {
        let mut state = BroadcastState::new();
        let id = state.register().expect("注册");
        let request = |seq: u64| ProjectionResyncRequest {
            session: "S-1".to_string(),
            epoch: Some("ep-1".to_string()),
            seq: Some(seq),
        };
        assert!(state.request_resync(id, request(1)));
        assert!(state.request_resync(id, request(2)), "重复请求覆盖旧值");
        let taken = state.take_resync(id).expect("可取");
        assert_eq!(taken.base(), Some(("ep-1", 2)));
        assert!(state.take_resync(id).is_none(), "取出即消费");
        // 未注册连接返回 false（不 panic）。
        assert!(!state.request_resync(ClientId(999), request(3)));
        // 无 epoch 或无 seq 视为无 base。
        let incomplete = ProjectionResyncRequest {
            session: "S-1".to_string(),
            epoch: None,
            seq: Some(3),
        };
        assert_eq!(incomplete.base(), None);
    }

    /// 低危拒绝服务收口：resync 在节流窗口内只处理一次，重复请求合并且不丢失。
    #[test]
    fn resync_requests_are_throttled_but_not_lost() {
        let mut state = BroadcastState::new();
        let id = state.register().expect("注册");
        let request = ProjectionResyncRequest {
            session: "S-1".to_string(),
            epoch: Some("ep-1".to_string()),
            seq: Some(1),
        };
        assert!(state.request_resync(id, request.clone()));
        assert!(state.take_resync(id).is_some(), "首次立即可取");
        assert!(state.request_resync(id, request));
        assert!(state.take_resync(id).is_none(), "窗口内不得再次触发查询");
        std::thread::sleep(RESYNC_MIN_INTERVAL + Duration::from_millis(10));
        assert!(state.take_resync(id).is_some(), "窗口过后补上，不丢失");
    }

    /// T439：投影水位按会话记录且有界；增量只发给 base 严丝合缝的订阅者，
    /// 对不上者跳过（gap 由客户端 resync 收口）。
    #[test]
    fn projection_deltas_follow_subscriber_bases_and_skip_gaps() {
        let mut state = BroadcastState::new();
        let aligned = state.register().expect("注册");
        let behind = state.register().expect("注册");
        let other_session = state.register().expect("注册");
        state.record_projection(aligned, "S-1", "ep-1", 10);
        state.record_projection(behind, "S-1", "ep-1", 9);
        state.record_projection(other_session, "S-2", "ep-1", 10);
        assert_eq!(state.projection_base(aligned, "S-1"), Some(("ep-1", 10)));

        let delta = ProjectionDelta {
            epoch: "ep-1".to_string(),
            from_seq: 10,
            to_seq: 11,
            ops: Vec::new(),
            active_input_client_id: None,
            active_input_interrupted: false,
        };
        let overflowed = state
            .broadcast_projection_delta("S-1", &delta)
            .expect("载荷合法");
        assert!(overflowed.is_empty());
        assert_eq!(
            state.projection_base(aligned, "S-1"),
            Some(("ep-1", 11)),
            "对齐的订阅者收到增量并推进水位"
        );
        assert_eq!(
            state.projection_base(behind, "S-1"),
            Some(("ep-1", 9)),
            "落后的订阅者不推进（等 resync）"
        );
        assert_eq!(
            state.queue_mut(aligned).expect("在册").len(),
            1,
            "只有对齐者收到一帧"
        );
        assert!(state.queue_mut(behind).expect("在册").is_empty());

        // epoch 不同：任何订阅者都不收。
        let other_epoch = ProjectionDelta {
            epoch: "ep-2".to_string(),
            from_seq: 10,
            to_seq: 11,
            ops: Vec::new(),
            active_input_client_id: None,
            active_input_interrupted: false,
        };
        let overflowed = state
            .broadcast_projection_delta("S-1", &other_epoch)
            .expect("载荷合法");
        assert!(overflowed.is_empty());
        assert_eq!(
            state.projection_base(aligned, "S-1"),
            Some(("ep-1", 11)),
            "epoch 不同不推进"
        );

        // 会话水位有界：超过上限淘汰最早的会话（不无界增长）。
        for index in 0..(MAX_PROJECTION_SESSIONS_PER_CLIENT + 3) {
            state.record_projection(aligned, &format!("S-extra-{index}"), "ep-1", 1);
        }
        assert_eq!(
            state.projection_base(aligned, "S-1"),
            None,
            "最早会话被淘汰"
        );
    }

    /// T439：投影回复推送遵守消息大小上限；未知连接安静返回 false。
    #[test]
    fn projection_reply_push_is_bounded() {
        let mut state = BroadcastState::new();
        let id = state.register().expect("注册");
        assert!(
            !state
                .push_text(id, r#"{"type":"projection.resume"}"#)
                .expect("合法")
        );
        assert_eq!(state.queue_mut(id).expect("在册").len(), 1);
        let oversized = "x".repeat(security::MAX_MESSAGE_BYTES + 1);
        let err = state.push_text(id, &oversized).expect_err("超限必须拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState, "{err}");
        assert!(!state.push_text(ClientId(999), "{}").expect("未知连接"));
    }
}
