//! 客户端安装身份（z.A.001／FR-810，设计卡决策 3）。
//!
//! 上游 `clientId` 是**客户端首装生成、跨连接持久**的安装标识，与
//! `connectionId` 分离、不参与路由与鉴权（见 `specs/004-zcode420-full-alignment/inventory/design-active-input-client-id.md`
//! 第 1 节，证据路径与 commit 记在 `inventory/batch-1-a-d.md`）。
//! 本模块只承担两件事：
//!
//! 1. **生成**：首装时产生一个新值（随机、有界、只含 [`InputClientId`] 允许的字符）；
//! 2. **载入**：从本地存储读回既有值；值缺失、损坏或越界时**重新生成并覆盖**，
//!    不伪造、也不把损坏值当成有效身份。
//!
//! 存储介质由调用方注入（[`ClientIdStorage`]），本模块不直接触文件系统：四端各自的
//! 落点不同（Web 用 localStorage 等价物，CUI／TUI／GUI 用本地配置目录），把介质
//! 与裁决分开，才能在无副作用测试里穷举全部分支。
//!
//! **非目标**：不由服务端按连接地址、User-Agent 或连接级 `ClientId(u64)` 代填；
//! 不把该值用于鉴权、路由或日志。

use std::fmt;

use whcode_domain::{ErrorCode, InputClientId, WhError};

/// 生成新身份时使用的随机字节数。
///
/// 16 字节（128 位）足以让同一安装的标识在可枚举的客户端集合内不碰撞；输出为
/// 小写十六进制，长度 32，远低于 [`whcode_domain::MAX_CLIENT_ID_LEN`]。
pub const CLIENT_ID_RANDOM_BYTES: usize = 16;

/// 本地存储介质（由调用方实现；四端落点不同）。
///
/// 只暴露“读原始值”与“写新值”两个动作，不暴露路径：介质可以是一次性的
/// localStorage 读取，也可以是配置文件读写，裁决逻辑不依赖哪一种。
pub trait ClientIdStorage {
    /// 读取已存原始值；从未写入时返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 读取本身失败（权限、IO 错误）时返回错误；调用方据此决定是 fail closed 还是
    /// 重新生成——本模块把该决定留给调用方，因为“读不到”与“没有”语义不同。
    fn read_raw(&self) -> Result<Option<String>, WhError>;

    /// 写入新值（覆盖既有值）。
    ///
    /// # Errors
    ///
    /// 写入失败时返回错误。
    fn write_raw(&self, raw: &str) -> Result<(), WhError>;
}

/// 随机源（可注入，便于测试确定性）。
pub trait ClientIdRandom {
    /// 产生 `len` 字节填充至 `out`。
    fn fill(&self, out: &mut [u8]);
}

/// 载入结论（区分“复用既有”与“新生成”，供登记与测试判定）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientIdLoadOutcome {
    /// 复用了已存的有效身份。
    Reused(InputClientId),
    /// 已存值缺失或不可用，重新生成并写入。
    Regenerated {
        /// 新身份。
        client_id: InputClientId,
        /// 为什么重新生成（缺失／非法／越界），供诊断；不含原始值。
        reason: ClientIdInvalidReason,
    },
}

impl ClientIdLoadOutcome {
    /// 取得身份（两种结论都有值）。
    #[must_use]
    pub fn client_id(&self) -> &InputClientId {
        match self {
            Self::Reused(client_id) | Self::Regenerated { client_id, .. } => client_id,
        }
    }

    /// 是否发生过重新生成。
    #[must_use]
    pub fn regenerated(&self) -> bool {
        matches!(self, Self::Regenerated { .. })
    }
}

/// 已存值不可用的原因（闭集；诊断用，**不含原始值**——该值不得进日志）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientIdInvalidReason {
    /// 从未写入。
    Missing,
    /// 形态非法（空、超长或含不允许字符）。
    Malformed,
}

impl fmt::Display for ClientIdInvalidReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Missing => "尚未生成",
            Self::Malformed => "已存值形态非法",
        })
    }
}

/// 从随机源生成一个新的合法身份。
///
/// # Errors
///
/// 生成结果不满足 [`InputClientId`] 约束时返回 `parse_error`（理论上不发生：
/// 十六进制字母数字恒合法，长度恒为 32）。
pub fn generate(random: &dyn ClientIdRandom) -> Result<InputClientId, WhError> {
    let mut bytes = [0_u8; CLIENT_ID_RANDOM_BYTES];
    random.fill(&mut bytes);
    let raw = whcode_domain::hash::hex_lower(&bytes);
    InputClientId::parse(&raw)
}

/// 载入既有身份；不可用时生成并写入。
///
/// # Errors
///
/// 存储读取失败时**不**静默重新生成（那会把“读不到”误当成“没有”，让同一安装
/// 每轮换新身份并污染事件历史）：直接返回错误，由调用方 fail closed 或明确降级。
/// 写入失败同样返回错误——生成但未持久化会让下一次又换身份。
pub fn load_or_generate(
    storage: &dyn ClientIdStorage,
    random: &dyn ClientIdRandom,
) -> Result<ClientIdLoadOutcome, WhError> {
    let (reason, stored) = match storage.read_raw()? {
        Some(raw) => match InputClientId::parse(&raw) {
            Ok(client_id) => return Ok(ClientIdLoadOutcome::Reused(client_id)),
            Err(_) => (ClientIdInvalidReason::Malformed, Some(raw)),
        },
        None => (ClientIdInvalidReason::Missing, None),
    };
    // 非法存量不参与任何判定，只用于决定是否覆盖；其内容不进入错误消息。
    drop(stored);
    let client_id = generate(random)?;
    storage.write_raw(client_id.as_str())?;
    Ok(ClientIdLoadOutcome::Regenerated { client_id, reason })
}

/// 把载入结论转成“随命令信封传递”的值。
///
/// 复用与重新生成都携带身份；`None` 只在调用方明确选择匿名路径时使用
/// （例如无本地配置目录可用）。
#[must_use]
pub fn envelope_client_id(outcome: &ClientIdLoadOutcome) -> Option<InputClientId> {
    Some(outcome.client_id().clone())
}

/// 构造身份相关错误（统一 `invalid_state` 口径，不插值原始值）。
#[must_use]
pub fn storage_error(context: &str) -> WhError {
    WhError::new(ErrorCode::InvalidState, format!("客户端身份{context}"))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// 内存存储夹具：记录写入次数，可注入读取失败。
    struct MemoryStorage {
        raw: RefCell<Option<String>>,
        writes: RefCell<usize>,
        read_error: bool,
        write_error: bool,
    }

    impl MemoryStorage {
        fn new(raw: Option<&str>) -> Self {
            Self {
                raw: RefCell::new(raw.map(str::to_string)),
                writes: RefCell::new(0),
                read_error: false,
                write_error: false,
            }
        }

        fn with_read_error() -> Self {
            Self {
                read_error: true,
                ..Self::new(None)
            }
        }

        fn with_write_error() -> Self {
            Self {
                write_error: true,
                ..Self::new(None)
            }
        }
    }

    impl ClientIdStorage for MemoryStorage {
        fn read_raw(&self) -> Result<Option<String>, WhError> {
            if self.read_error {
                return Err(WhError::invalid_state("读取失败"));
            }
            Ok(self.raw.borrow().clone())
        }

        fn write_raw(&self, raw: &str) -> Result<(), WhError> {
            if self.write_error {
                return Err(WhError::invalid_state("写入失败"));
            }
            *self.writes.borrow_mut() += 1;
            *self.raw.borrow_mut() = Some(raw.to_string());
            Ok(())
        }
    }

    /// 确定性随机源：每次按递增种子填充，避免同一次测试内重复。
    struct SeqRandom(RefCell<u8>);

    impl ClientIdRandom for SeqRandom {
        fn fill(&self, out: &mut [u8]) {
            let mut seed = self.0.borrow_mut();
            *seed = seed.wrapping_add(1);
            for (index, byte) in out.iter_mut().enumerate() {
                *byte = (*seed).wrapping_add(index as u8);
            }
        }
    }

    /// 首装：缺失即生成、写入一次，值合法且可再次复用。
    #[test]
    fn missing_value_generates_and_persists() {
        let storage = MemoryStorage::new(None);
        let random = SeqRandom(RefCell::new(0));
        let first = load_or_generate(&storage, &random).expect("首次载入");
        assert!(first.regenerated(), "首装必须生成");
        assert_eq!(*storage.writes.borrow(), 1, "生成后必须写入");
        assert_eq!(
            storage.raw.borrow().as_deref(),
            Some(first.client_id().as_str()),
            "写入值即返回值"
        );
        assert_eq!(
            InputClientId::parse(first.client_id().as_str())
                .expect("存值必须合法")
                .as_str(),
            first.client_id().as_str()
        );

        let second = load_or_generate(&storage, &random).expect("再次载入");
        assert!(!second.regenerated(), "既有合法值必须复用");
        assert_eq!(second.client_id(), first.client_id());
        assert_eq!(*storage.writes.borrow(), 1, "复用不写盘");
    }

    /// 非法存量：重新生成并覆盖，原因登记为形态非法，错误消息不含原始值。
    #[test]
    fn malformed_value_regenerates_and_reports_reason_without_leaking() {
        for raw in ["", "含中文", "a b", &"x".repeat(129)] {
            let storage = MemoryStorage::new(Some(raw));
            let random = SeqRandom(RefCell::new(7));
            let outcome = load_or_generate(&storage, &random).expect("载入");
            assert!(outcome.regenerated(), "{raw:?} 必须重新生成");
            assert!(
                matches!(
                    outcome,
                    ClientIdLoadOutcome::Regenerated {
                        reason: ClientIdInvalidReason::Malformed,
                        ..
                    }
                ),
                "原因必须是形态非法"
            );
            assert_eq!(*storage.writes.borrow(), 1, "覆盖写入一次");
            assert!(
                !storage.raw.borrow().as_deref().unwrap_or("").is_empty(),
                "覆盖后必须非空"
            );
        }
    }

    /// 合法但超界外的边界值（恰好上限）必须复用，不被误判为非法。
    #[test]
    fn boundary_length_value_is_reused() {
        let raw = "a".repeat(whcode_domain::MAX_CLIENT_ID_LEN);
        let storage = MemoryStorage::new(Some(&raw));
        let outcome = load_or_generate(&storage, &SeqRandom(RefCell::new(1))).expect("载入");
        assert!(!outcome.regenerated(), "恰好上限必须复用");
        assert_eq!(outcome.client_id().as_str(), raw);
        assert_eq!(*storage.writes.borrow(), 0);
    }

    /// 读取失败不静默换身份（否则每次启动都变，污染历史），直接报错。
    #[test]
    fn read_error_fails_closed_without_regenerating() {
        let storage = MemoryStorage::with_read_error();
        let random = SeqRandom(RefCell::new(1));
        let err = load_or_generate(&storage, &random).expect_err("读取失败必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
        assert_eq!(*storage.writes.borrow(), 0, "读取失败不得写盘");
    }

    /// 写入失败报错（生成但未持久化会导致下一轮再换身份）。
    #[test]
    fn write_error_is_surfaced() {
        let storage = MemoryStorage::with_write_error();
        let random = SeqRandom(RefCell::new(1));
        let err = load_or_generate(&storage, &random).expect_err("写入失败必须报错");
        assert_eq!(err.code, ErrorCode::InvalidState);
    }

    /// 生成值形态：小写十六进制、长度 32、恒可解析；两次生成互不相同。
    #[test]
    fn generated_values_are_valid_and_distinct() {
        let random = SeqRandom(RefCell::new(0));
        let first = generate(&random).expect("生成");
        let second = generate(&random).expect("生成");
        assert_ne!(first.as_str(), second.as_str(), "两次生成不得相同");
        for value in [first, second] {
            let raw = value.as_str();
            assert_eq!(raw.len(), CLIENT_ID_RANDOM_BYTES * 2, "{raw}");
            assert!(
                raw.chars()
                    .all(|character| character.is_ascii_hexdigit() && !character.is_uppercase()),
                "必须是小写十六进制：{raw}"
            );
        }
    }

    /// 信封携带：两种结论都给出身份（匿名只允许调用方显式选择）。
    #[test]
    fn outcome_always_yields_envelope_identity() {
        let reused = ClientIdLoadOutcome::Reused(InputClientId::parse("web-1").expect("合法"));
        assert_eq!(
            envelope_client_id(&reused).map(|value| value.as_str().to_string()),
            Some("web-1".to_string())
        );
    }
}
