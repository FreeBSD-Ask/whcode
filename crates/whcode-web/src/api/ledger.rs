//! Web 写请求的幂等台账（`commandId` 解析、有界缓存与重放；006 SA-002 从 `api.rs` 拆出）。

use super::*;

///
/// 约定：写请求体顶层可选 `commandId`（camelCase，与 whcode 一致）；非 JSON 体或
/// 缺字段返回 `None`（由路由自身的参数校验决定是否合法）。非法 ID 显式报错，
/// 不静默忽略——忽略会使用户以为重放受保护，而实际上没有。
///
/// # Errors
///
/// `commandId` 非字符串、空白、超长或含不允许字符时返回 `parse_error`。
pub fn request_command_id(body: &[u8]) -> Result<Option<String>, WhError> {
    if body.is_empty() {
        return Ok(None);
    }
    let value: serde_json::Value = match serde_json::from_slice(body) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    let Some(raw) = value.get("commandId") else {
        return Ok(None);
    };
    let Some(raw) = raw.as_str() else {
        return Err(WhError::parse_error("commandId 必须是字符串"));
    };
    let id = whcode_app::commands::CommandId::parse(raw)?;
    Ok(Some(id.as_str().to_string()))
}

/// 幂等台账容量（条；有界。只缓存 2xx 完整响应，供同 `commandId` 重放）。
pub const MAX_COMMAND_RESPONSES: usize = 64;
/// 单条缓存响应的字节上限：超过则不记账（重放退化为重新执行，不放大内存）。
pub const MAX_COMMAND_RESPONSE_BYTES: usize = 256 * 1024;
/// 台账缓存响应体的总字节上限（超限淘汰最旧，NFR-215 有界）。
pub const MAX_COMMAND_RESPONSE_TOTAL_BYTES: usize = 2 * 1024 * 1024;

/// Web 写请求的幂等响应台账（单线程服务循环持有；`Mutex` 仅提供内部可变性，
/// 无跨线程竞争——不新增线程、不等待）。
///
/// 语义边界：只记录 **2xx** 响应；失败请求不记账（允许同 ID 重试，失败原因不被
/// 幂等吞掉）。跨重启不恢复（`commandId` 属于连接代际，与 whcode 的 epoch 边界一致）。
#[derive(Debug, Default)]
pub struct CommandLedger {
    entries: std::collections::VecDeque<(String, HttpResponse)>,
}

impl CommandLedger {
    /// 空台账。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 查到已记录的响应（命中即原样回放，不再执行命令）。
    #[must_use]
    pub fn get(&self, command_id: &str) -> Option<&HttpResponse> {
        self.entries
            .iter()
            .find(|(id, _)| id == command_id)
            .map(|(_, response)| response)
    }

    /// 记录一次成功响应（同 ID 旧记录被替换；超容量或超字节预算淘汰最旧）。
    ///
    /// 超过 [`MAX_COMMAND_RESPONSE_BYTES`] 的响应不记账：幂等重放退化为重新执行，
    /// 而不是把大响应常驻内存（NFR-215）。
    pub fn record(&mut self, command_id: &str, response: HttpResponse) {
        if response.body.len() > MAX_COMMAND_RESPONSE_BYTES {
            return;
        }
        self.entries.retain(|(id, _)| id != command_id);
        self.entries.push_back((command_id.to_string(), response));
        while self.entries.len() > MAX_COMMAND_RESPONSES
            || self.cached_bytes() > MAX_COMMAND_RESPONSE_TOTAL_BYTES
        {
            self.entries.pop_front();
        }
    }

    /// 已缓存响应体的总字节数（字节预算维护与测试用）。
    pub(crate) fn cached_bytes(&self) -> usize {
        self.entries
            .iter()
            .map(|(_, response)| response.body.len())
            .sum()
    }

    /// 已记录条数（有界性测试）。
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
