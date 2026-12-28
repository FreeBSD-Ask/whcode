//! 连接读写泵：请求判定、读写阶段与订阅者泵（006 SA-002 从 `serve.rs` 按面拆出）。

use super::panels::*;
use super::routes::*;
use super::serve_security::*;
use super::state::*;
use super::ws_frames::*;
use super::*;

/// 请求泵的参数组：装配根注入的共享只读服务句柄 ＋ 每 tick 的活跃 turn 计数。
///
/// 分组只为把泵函数参数个数收在 clippy 默认阈值（7）内，不引入新状态；生命周期
/// 与调用帧同长（`&'a`），不跨 tick 持有。
pub(crate) struct PumpContext<'a> {
    pub(crate) turn_conn: &'a Arc<Mutex<Connection>>,
    pub(crate) actor: &'a Actor,
    pub(crate) security: &'a ServeSecurity,
    pub(crate) workspace_root: Option<&'a Path>,
    /// 活跃 turn 槽位（原子；见 `serve_loop` 的创建处）。
    pub(crate) active_turns: &'a Arc<AtomicUsize>,
    /// 附件暂存（T463／ADR-128；请求线程与 turn worker 共享）。
    pub(crate) attachments: &'a Arc<Mutex<whcode_web::attachments::AttachmentStash>>,
}

/// 推进单个连接：按阶段读（请求/WS 帧）与写（响应/出站队列）各尽力一次。
pub(crate) fn pump_client(
    client: &mut Client,
    state: &mut BroadcastState,
    conn: Option<&mut Connection>,
    pumps: &PumpContext<'_>,
    progressed: &mut bool,
) {
    if client.dead {
        return;
    }
    if matches!(&client.phase, Phase::TurnPending { .. }) {
        // 增量排水与完成收敛在服务循环层统一做（需访问全部客户端做广播/收敛）。
        return;
    }
    if matches!(&client.phase, Phase::Reading { .. }) {
        pump_reading(client, conn, pumps, state, progressed);
        return;
    }
    if matches!(&client.phase, Phase::Subscriber { .. }) {
        pump_subscriber(client, state, progressed);
        return;
    }
    if matches!(&client.phase, Phase::Writing { .. }) {
        pump_writing(client, state, progressed);
        return;
    }
    pump_closing(client, progressed);
}

/// HTTP 请求读取泵：非阻塞读 + 有界累积 + 完整性判定；完成后路由。
pub(crate) fn pump_reading(
    client: &mut Client,
    conn: Option<&mut Connection>,
    pumps: &PumpContext<'_>,
    state: &mut BroadcastState,
    progressed: &mut bool,
) {
    read_request_bytes(client, progressed);
    if client.dead {
        return;
    }
    // 空闲超时之外还有总时限：每 4 秒发一字节即可让空闲计时永不触发，
    // 慢连接会无限占用连接槽（slowloris，NFR-215）。
    let reading_deadline = if client.io.is_handshaking() {
        TLS_HANDSHAKE_DEADLINE
    } else {
        REQUEST_READ_DEADLINE
    };
    if client.last_active.elapsed() >= REQUEST_IDLE_TIMEOUT
        || client.accepted_at.elapsed() >= reading_deadline
    {
        // TLS 握手沿用同一空闲上限（ADR-040 决策 3）：握手未完成时还没有 HTTPS 明文
        // 通道，回 400 无意义，直接关闭；握手完成后保持既有 400 语义。
        if client.io.is_handshaking() {
            client.dead = true;
            return;
        }
        let reply = Reply::plain(HttpResponse::text(400, "bad request"));
        enter_writing(client, &reply, None);
        return;
    }
    let outcome = {
        let Phase::Reading {
            buf,
            header_end,
            content_length,
        } = &mut client.phase
        else {
            return;
        };
        let total_limit =
            security::message_limit_for_path(request_path_prefix(buf)) + REQUEST_HEADER_CAP;
        judge_request(buf, header_end, content_length, total_limit)
    };
    match outcome {
        RequestOutcome::Pending => {}
        RequestOutcome::Oversize => {
            let reply = Reply::plain(HttpResponse::text(400, "bad request"));
            enter_writing(client, &reply, None);
        }
        RequestOutcome::Complete(raw) => {
            let reply = match conn {
                Some(conn) => respond(
                    conn,
                    pumps.turn_conn,
                    &raw,
                    pumps.actor,
                    pumps.security,
                    pumps.workspace_root,
                    pumps.active_turns,
                    Some(pumps.attachments),
                ),
                None => busy_or_static(&raw, pumps.security, pumps.actor),
            };
            route_reply(client, reply, state);
        }
    }
}

/// 请求完整性判定结果（把判定与副作用分开，避免阶段借用纠缠）。
pub(crate) enum RequestOutcome {
    /// 还没读齐，等下一个 tick。
    Pending,
    /// 超过请求上限 → 400。
    Oversize,
    /// 完整请求字节。
    Complete(Vec<u8>),
}

/// 判定请求是否完整（纯函数：读循环与请求泵共用同一判据）。
///
/// 上限判定先于完整性判定；总长加法一律饱和，绝不因 `usize` 回绕把越限请求
/// 误判为完整（安全审计 2026-12-20）。
pub(crate) fn judge_request(
    buf: &mut Vec<u8>,
    header_end: &mut Option<usize>,
    content_length: &mut usize,
    total_limit: usize,
) -> RequestOutcome {
    if buf.len() > total_limit {
        return RequestOutcome::Oversize;
    }
    if header_end.is_none()
        && let Some(position) = find_subsequence(buf, b"\r\n\r\n")
    {
        *header_end = Some(position);
        *content_length = header_content_length(&buf[..position]);
    }
    match *header_end {
        // 声明的总长本身越限 → 直接 400。
        Some(end) if end.saturating_add(4).saturating_add(*content_length) > total_limit => {
            RequestOutcome::Oversize
        }
        Some(end) if buf.len() >= end.saturating_add(4).saturating_add(*content_length) => {
            RequestOutcome::Complete(std::mem::take(buf))
        }
        _ => RequestOutcome::Pending,
    }
}

/// 非阻塞读尽当前可读字节（有界累积在 [`Phase::Reading`] 的 buf 中）。
/// 从缓冲中的请求行取路径（未读齐请求行时返回空串＝按默认上限）。
///
/// 只读第一行，不做完整 HTTP 解析——用于在读取阶段选择请求体上限
/// （T463／ADR-128 §2.5：仅附件上传路由放宽）。
pub(crate) fn request_path_prefix(buf: &[u8]) -> &str {
    let end = buf
        .iter()
        .position(|&byte| byte == b'\n')
        .unwrap_or(buf.len());
    let line = std::str::from_utf8(&buf[..end]).unwrap_or("");
    let mut parts = line.split_whitespace();
    let _method = parts.next();
    parts.next().unwrap_or("")
}

/// 非阻塞读尽当前可读字节（有界累积在 [`Phase::Reading`] 的 buf 中）。
pub(crate) fn read_request_bytes(client: &mut Client, progressed: &mut bool) {
    let mut chunk = [0u8; 4096];
    loop {
        match client.io.read_plain(&mut chunk) {
            Ok(0) => {
                // 对端关闭：半途请求无法也不必响应（原实现读到 EOF 同样失败）。
                client.dead = true;
                return;
            }
            Ok(n) => {
                *progressed = true;
                client.last_active = Instant::now();
                // 上限必须在循环内即时生效：只在 WouldBlock 后判定的话，
                // 持续压满套接字缓冲的发送方能让 buf 无界增长（NFR-215）。
                let over_limit = if let Phase::Reading { buf, .. } = &mut client.phase {
                    buf.extend_from_slice(&chunk[..n]);
                    buf.len()
                        > security::message_limit_for_path(request_path_prefix(buf))
                            + REQUEST_HEADER_CAP
                } else {
                    false
                };
                if over_limit {
                    return;
                }
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => return,
            Err(err) => {
                report_tls_failure(client, &err);
                client.dead = true;
                return;
            }
        }
    }
}

/// 打印 TLS 协议层失败原因（不含密钥/证书正文），并保留明文 socket 错误的既有静默语义。
pub(crate) fn report_tls_failure(client: &Client, err: &std::io::Error) {
    if err.kind() != ErrorKind::InvalidData {
        return;
    }
    let peer = client
        .io
        .peer_addr()
        .map_or_else(|_| "未知地址".to_string(), |addr| addr.to_string());
    eprintln!("TLS 连接 {peer} 握手或解密失败，已关闭：{err}");
}

/// 路由响应：普通 HTTP → 写完即断（`connection: close` 不变）；WS 101 → 注册为
/// 订阅者并保持连接；注册被拒（超订阅者上限）→ 握手 + 1013 关闭帧后断开（显式拒绝）。
pub(crate) fn route_reply(client: &mut Client, reply: Reply, state: &mut BroadcastState) {
    if let Some(pending) = reply.turn_pending {
        // ADR-058：连接转入 TurnPending——响应待写，增量在服务循环层排水广播。
        client.phase = Phase::TurnPending {
            session: pending.session,
            request_id: pending.request_id,
            progress: pending.progress,
            done: pending.done,
            worker: pending.worker,
            dropped: pending.dropped,
        };
        client.last_active = Instant::now();
        return;
    }
    if !reply.ws_upgrade {
        enter_writing(client, &reply, None);
        return;
    }
    match state.register() {
        Ok(id) => enter_writing(client, &reply, Some(id)),
        Err(_) => {
            let mut bytes = render_response(&reply.response, &client.csp);
            bytes.extend_from_slice(&close_frame(CLOSE_TRY_AGAIN_LATER));
            enter_writing_bytes(client, bytes, None);
        }
    }
}

/// 进入响应写出阶段（`pos: 0`；写停滞计时从此刻起）。
pub(crate) fn enter_writing(
    client: &mut Client,
    reply: &Reply,
    become_subscriber: Option<ClientId>,
) {
    let bytes = render_response(&reply.response, &client.csp);
    enter_writing_bytes(client, bytes, become_subscriber);
}

pub(crate) fn enter_writing_bytes(
    client: &mut Client,
    buf: Vec<u8>,
    become_subscriber: Option<ClientId>,
) {
    client.phase = Phase::Writing {
        buf,
        pos: 0,
        become_subscriber,
    };
    client.last_active = Instant::now();
}

/// 响应写出泵：非阻塞写，PartialWrite 留待下个 tick；写完按语义转移或关闭。
pub(crate) fn pump_writing(client: &mut Client, state: &mut BroadcastState, progressed: &mut bool) {
    if client.last_active.elapsed() >= WRITE_STALL_TIMEOUT {
        // 对端不读：放弃。已注册但握手未写完的订阅者必须注销（注册发生在写出前）。
        if let Phase::Writing {
            become_subscriber: Some(id),
            ..
        } = &client.phase
        {
            state.unregister(*id);
        }
        client.dead = true;
        return;
    }
    let (mut buf, mut pos, become_subscriber) = match &mut client.phase {
        Phase::Writing {
            buf,
            pos,
            become_subscriber,
        } => (std::mem::take(buf), *pos, *become_subscriber),
        _ => return,
    };
    while pos < buf.len() {
        match client.io.write_plain(&buf[pos..]) {
            Ok(0) => break,
            Ok(n) => {
                pos += n;
                client.last_active = Instant::now();
                *progressed = true;
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => break,
            Err(_) => {
                if let Some(id) = become_subscriber {
                    state.unregister(id);
                }
                client.dead = true;
                return;
            }
        }
    }
    if pos >= buf.len() {
        // TLS 下“接受明文字节”不等于“已发送”：仍有暂存明文或待写密文时保持本阶段，
        // 下一 tick 继续刷出（写停滞上限照旧生效）。
        if pending_after_flush(client, progressed) {
            if let Phase::Writing { buf: slot, pos, .. } = &mut client.phase {
                slot.clear();
                *pos = 0;
            }
            return;
        }
        match become_subscriber {
            Some(id) => {
                client.phase = Phase::Subscriber {
                    id,
                    input: Vec::new(),
                    out: None,
                };
            }
            None => client.dead = true,
        }
    } else {
        buf.drain(..pos);
        if let Phase::Writing { buf: slot, .. } = &mut client.phase {
            *slot = buf;
        }
    }
}

/// 尽力刷出待写字节；返回 `true` 表示仍有未送达字节（调用方不得结束阶段）。
///
/// 明文连接恒为 `false`（无 TLS 缓冲），因此既有明文语义不变。刷出有进展时刷新
/// `last_active`，避免“慢但对端仍在读”的连接被写停滞上限误杀。
pub(crate) fn pending_after_flush(client: &mut Client, progressed: &mut bool) -> bool {
    match client.io.flush_written() {
        Ok(written) => {
            if written > 0 {
                *progressed = true;
                client.last_active = Instant::now();
            }
        }
        Err(_) => {
            client.dead = true;
            return true;
        }
    }
    client.io.has_pending_output()
}

/// 收尾写出泵（错误响应/关闭帧）：写完即断；停滞超 [`WRITE_STALL_TIMEOUT`] 断开。
pub(crate) fn pump_closing(client: &mut Client, progressed: &mut bool) {
    if client.last_active.elapsed() >= WRITE_STALL_TIMEOUT {
        client.dead = true;
        return;
    }
    let (mut buf, mut pos) = match &mut client.phase {
        Phase::Closing { buf, pos } => (std::mem::take(buf), *pos),
        _ => return,
    };
    while pos < buf.len() {
        match client.io.write_plain(&buf[pos..]) {
            Ok(0) => break,
            Ok(n) => {
                pos += n;
                client.last_active = Instant::now();
                *progressed = true;
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => break,
            Err(_) => {
                client.dead = true;
                return;
            }
        }
    }
    if pos >= buf.len() {
        // TLS 待写密文未送达时不提前断开（否则关闭帧会被截断）。
        if pending_after_flush(client, progressed) {
            if let Phase::Closing { buf: slot, pos, .. } = &mut client.phase {
                slot.clear();
                *pos = 0;
            }
            return;
        }
        client.dead = true;
    } else {
        buf.drain(..pos);
        if let Phase::Closing { buf: slot, .. } = &mut client.phase {
            *slot = buf;
        }
    }
}

/// 订阅者泵：读入站帧（ping→pong、close→注销、超限/分片/非文本→只断该客户端）
/// 并写出站队列。
pub(crate) fn pump_subscriber(
    client: &mut Client,
    state: &mut BroadcastState,
    progressed: &mut bool,
) {
    let id = match &client.phase {
        Phase::Subscriber { id, .. } => *id,
        _ => return,
    };
    read_subscriber_bytes(client, state, progressed);
    if !client.dead {
        write_subscriber_queue(client, state, id, progressed);
    }
}

/// 订阅者入站读取：非阻塞读 + 逐块消化完整帧（入站缓冲不随流水帧无界增长）。
pub(crate) fn read_subscriber_bytes(
    client: &mut Client,
    state: &mut BroadcastState,
    progressed: &mut bool,
) {
    let id = match &client.phase {
        Phase::Subscriber { id, .. } => *id,
        _ => return,
    };
    let mut chunk = [0u8; 4096];
    loop {
        match client.io.read_plain(&mut chunk) {
            Ok(0) => {
                client.dead = true; // 对端关闭
                return;
            }
            Ok(n) => {
                *progressed = true;
                client.last_active = Instant::now();
                if let Phase::Subscriber { input, .. } = &mut client.phase {
                    input.extend_from_slice(&chunk[..n]);
                }
                process_ws_frames(client, state, id);
                if client.dead {
                    return;
                }
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => return,
            Err(err) => {
                report_tls_failure(client, &err);
                client.dead = true;
                return;
            }
        }
    }
}
