//! WebSocket 帧解析与订阅者队列管理（006 SA-002 从 `serve.rs` 按面拆出）。

use super::event_loop::*;
use super::serve_security::*;
use super::state::*;
use super::*;

/// WS 帧头（客户端→服务端；连接管理属本模块——`whcode-web::ws` 只做字节变换）。
pub(crate) struct WsFrameHeader {
    pub(crate) fin: bool,
    pub(crate) opcode: u8,
    pub(crate) masked: bool,
    pub(crate) payload_len: usize,
    pub(crate) header_len: usize,
}

/// 单帧解析结论。
pub(crate) enum WsDecision {
    /// 头未齐或载荷未齐：攒帧，等下一个 tick。
    Wait,
    /// 拒绝（附关闭码）：只断该客户端。
    Reject(u16),
    /// 一帧完整字节与帧头。
    Frame(WsFrameHeader, Vec<u8>),
}

/// 帧头解析结果。
pub(crate) enum WsHeader {
    NeedMore,
    /// 声明载荷超过 `MAX_MESSAGE_BYTES`：不等后续字节，立即拒绝（§10.2）。
    Oversize,
    Ready(WsFrameHeader),
}

/// 解析帧头（前 2/4/10 字节）；64 位长度立即按上限判定，避免为巨帧攒缓冲。
pub(crate) fn parse_ws_header(bytes: &[u8]) -> WsHeader {
    if bytes.len() < 2 {
        return WsHeader::NeedMore;
    }
    let fin = bytes[0] & 0x80 != 0;
    let opcode = bytes[0] & 0x0F;
    let masked = bytes[1] & 0x80 != 0;
    let mut header_len = 2usize;
    let payload_len = match (bytes[1] & 0x7F) as usize {
        126 => {
            if bytes.len() < 4 {
                return WsHeader::NeedMore;
            }
            header_len = 4;
            u16::from_be_bytes([bytes[2], bytes[3]]) as usize
        }
        127 => {
            if bytes.len() < 10 {
                return WsHeader::NeedMore;
            }
            header_len = 10;
            let declared = u64::from_be_bytes([
                bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
            ]);
            if declared > security::MAX_MESSAGE_BYTES as u64 {
                return WsHeader::Oversize;
            }
            declared as usize
        }
        len7 => len7,
    };
    if payload_len > security::MAX_MESSAGE_BYTES {
        return WsHeader::Oversize;
    }
    WsHeader::Ready(WsFrameHeader {
        fin,
        opcode,
        masked,
        payload_len,
        header_len,
    })
}

/// 逐帧消化入站缓冲：攒齐一帧处理一帧（增量解析）。
pub(crate) fn process_ws_frames(client: &mut Client, state: &mut BroadcastState, id: ClientId) {
    loop {
        if client.dead {
            return;
        }
        let decision = {
            let Phase::Subscriber { input, .. } = &mut client.phase else {
                return;
            };
            match parse_ws_header(input) {
                WsHeader::NeedMore => {
                    if input.len() > WS_INPUT_CAP {
                        // 纵深防御：合法流的部分帧不会触及该上限（单帧超限在头部即拒）。
                        WsDecision::Reject(CLOSE_MESSAGE_TOO_BIG)
                    } else {
                        WsDecision::Wait
                    }
                }
                WsHeader::Oversize => WsDecision::Reject(CLOSE_MESSAGE_TOO_BIG),
                WsHeader::Ready(header) => {
                    let total =
                        header.header_len + usize::from(header.masked) * 4 + header.payload_len;
                    if input.len() < total {
                        WsDecision::Wait
                    } else {
                        let frame: Vec<u8> = input.drain(..total).collect();
                        WsDecision::Frame(header, frame)
                    }
                }
            }
        };
        match decision {
            WsDecision::Wait => return,
            WsDecision::Reject(code) => {
                reject_subscriber(client, state, id, code);
                return;
            }
            WsDecision::Frame(header, frame) => {
                handle_client_frame(client, state, id, &header, &frame);
            }
        }
    }
}

/// 处理一帧：控制帧（ping/close）与文本帧；非文本/分片/未掩码 → 拒绝（语义与
/// `decode_client_frame` 一致，只断该客户端——Check 209）。
pub(crate) fn handle_client_frame(
    client: &mut Client,
    state: &mut BroadcastState,
    id: ClientId,
    header: &WsFrameHeader,
    frame: &[u8],
) {
    match header.opcode {
        0x8 => {
            // close：注销并回正常关闭帧（Closing 写完即断）。
            state.unregister(id);
            let buf = close_frame(CLOSE_NORMAL);
            client.phase = Phase::Closing { buf, pos: 0 };
            client.last_active = Instant::now();
        }
        0x9 => {
            // ping → pong（控制帧必须不分片且 ≤ 125 字节，RFC 6455 §5.5）。
            if !header.fin || !header.masked || header.payload_len > CONTROL_PAYLOAD_MAX {
                reject_subscriber(client, state, id, CLOSE_PROTOCOL_ERROR);
                return;
            }
            let payload = unmask(header, frame);
            let mut pong = Vec::with_capacity(payload.len() + 2);
            pong.push(0x8A);
            pong.push(payload.len() as u8);
            pong.extend_from_slice(&payload);
            if let Some(queue) = state.queue_mut(id)
                && queue.push(pong) == PushResult::Overflowed
            {
                client.dead = true; // reap 统一注销
            }
        }
        0xA => {
            // pong：忽略（心跳回执，无状态）。
        }
        _ => {
            // 数据帧：文本、无分片、掩码语义与 decode_client_frame 一致。
            // v1 事件广播是单向流；唯一被消费的客户端文本是投影 resync（T439）：
            // 登记到该订阅者待处理槽（每订阅者一条，tick 内应答）。
            if !header.fin {
                // 分片不支持（M6 口径），拒绝语义不变。
                reject_subscriber(client, state, id, CLOSE_PROTOCOL_ERROR);
                return;
            }
            match ws::decode_client_frame(frame, security::MAX_MESSAGE_BYTES) {
                Ok(text) => match parse_projection_resync(&text) {
                    Ok(Some(request)) => {
                        state.request_resync(id, request);
                    }
                    Ok(None) => {}
                    Err(reason) => {
                        let payload = serde_json::json!({
                            "type": "projection.error",
                            "reason": reason,
                            "message": "resync 请求字段非法（session 必填；epoch／seq 成对）",
                        })
                        .to_string();
                        match state.push_text(id, &payload) {
                            Ok(true) => client.dead = true,
                            Ok(false) => {}
                            Err(err) => eprintln!("投影请求错误帧超限：{err}"),
                        }
                    }
                },
                Err(_) => reject_subscriber(client, state, id, CLOSE_PROTOCOL_ERROR),
            }
        }
    }
}

/// 提取并去掩码的帧载荷（frame 已含完整头 + 掩码 + 载荷）。
pub(crate) fn unmask(header: &WsFrameHeader, frame: &[u8]) -> Vec<u8> {
    let mask_start = header.header_len;
    let payload_start = mask_start + 4;
    let mask = &frame[mask_start..payload_start];
    frame[payload_start..]
        .iter()
        .enumerate()
        .map(|(index, byte)| byte ^ mask[index % 4])
        .collect()
}

/// 拒绝订阅者：注销 + 尽力发送关闭帧后断开（只断该客户端，不影响他人）。
pub(crate) fn reject_subscriber(
    client: &mut Client,
    state: &mut BroadcastState,
    id: ClientId,
    code: u16,
) {
    state.unregister(id);
    let buf = close_frame(code);
    client.phase = Phase::Closing { buf, pos: 0 };
    client.last_active = Instant::now();
}

/// 订阅者出站写出：先写上一帧残余（PartialWrite），再从队列续弹；
/// 每帧写尽或 WouldBlock 为止（队列深度因此保持浅——Check 199 的时延保证落点）。
pub(crate) fn write_subscriber_queue(
    client: &mut Client,
    state: &mut BroadcastState,
    id: ClientId,
    progressed: &mut bool,
) {
    let mut pending = match &mut client.phase {
        Phase::Subscriber { out, .. } => out.take().unwrap_or_default(),
        _ => return,
    };
    loop {
        if pending.is_empty()
            && let Some(frame) = state.queue_mut(id).and_then(|queue| queue.pop())
        {
            pending = frame;
        }
        if pending.is_empty() {
            break;
        }
        match client.io.write_plain(&pending) {
            Ok(0) => break,
            Ok(n) => {
                pending.drain(..n);
                client.last_active = Instant::now();
                *progressed = true;
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => break,
            Err(_) => {
                client.dead = true; // reap 统一注销（socket RAII）
                break;
            }
        }
    }
    if let Phase::Subscriber { out, .. } = &mut client.phase {
        *out = (!pending.is_empty()).then_some(pending);
    }
}

/// 广播后即时刷新所有订阅者出站队列（正常客户端当帧送达；慢客户端队列抬升，
/// 涨满即被断——Check 199 的“断开慢者不停别人”落点）。
pub(crate) fn flush_queues(
    clients: &mut [Client],
    state: &mut BroadcastState,
    progressed: &mut bool,
) {
    for client in clients.iter_mut() {
        if client.dead {
            continue;
        }
        let id = match &client.phase {
            Phase::Subscriber { id, .. } => *id,
            _ => continue,
        };
        write_subscriber_queue(client, state, id, progressed);
    }
}

/// 回收死连接（socket RAII：移除即关闭；订阅者移除即注销——重复注销幂等）。
pub(crate) fn reap(clients: &mut Vec<Client>, state: &mut BroadcastState) {
    for client in clients.iter_mut().filter(|client| client.dead) {
        if let Phase::Subscriber { id, .. } = &client.phase {
            state.unregister(*id);
        }
        // 断开前尽力送出已交给 TLS 的字节（关闭帧不得被静默丢弃）；错误可忽略——
        // 连接本就要关闭，失败不影响其他客户端。
        {
            let _value = client.io.flush();
        }
    }
    clients.retain(|client| !client.dead);
}

/// 服务端→客户端关闭帧（不掩码；2 字节状态码）。
pub(crate) fn close_frame(code: u16) -> Vec<u8> {
    vec![0x88, 0x02, (code >> 8) as u8, (code & 0xFF) as u8]
}

pub(crate) fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// 从请求头提取 `Content-Length`（缺失或非法按 0——本服务只消费 GET）。
pub(crate) fn header_content_length(headers: &[u8]) -> usize {
    let text = String::from_utf8_lossy(headers);
    text.lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0)
}

/// 认证与 Origin 前置守卫（ADR-022／ADR-023）：turn 拦截，以及 turn 期间仍可达的
/// 取消与 WS 握手，都必须先过这里——它们会写库或消耗凭据，而
/// `api::handle_request_with_llm` 的守卫在路由内部，覆盖不到 serve 层提前分流的路径。
pub(crate) fn check_request_guards(
    security: &ServeSecurity,
    request: &api::HttpRequest,
) -> Result<(), WhError> {
    security::check_auth(
        security.auth_enabled,
        security.token.as_deref(),
        request.header("authorization"),
    )?;
    let origins: Vec<&str> = security.origins.iter().map(String::as_str).collect();
    security::check_origin(&origins, request.header("origin"))
}

/// turn 繁忙的统一响应（ADR-058 §2.3）：503 ＋ 标准错误信封（`backpressure`，
/// `retryable = true`）＋ `Retry-After`。
///
/// 不用 `invalid_state`：同一错误码在 HTTP 面不能既映射 400 又映射 503，按码分派
/// 的客户端会产生歧义（评审异议 1）。
pub(crate) fn busy_response() -> HttpResponse {
    let error = WhError::backpressure(
        "turn 并发已满（上限 2）：请稍后重试，或用 POST /api/llm/cancel 取消进行中的 turn",
    );
    let mut response = api::error_response(&error);
    response
        .headers
        .push(("retry-after".to_string(), "1".to_string()));
    response
}
