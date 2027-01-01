//! 客户端安装身份的用户级存储介质（z.A.001／FR-810，设计卡决策 3）。
//!
//! [`whcode_app::input_client`] 只做裁决，不触文件系统；本模块是 CUI／TUI／GUI 三端
//! 共用的落点（装配根组装，前端不得自行打开配置）：把身份写进**用户级配置目录**
//! （[`whcode_platform::paths::user_config_dir`]）下的单文件。
//!
//! 为什么在用户级而不是工作区：上游语义是“客户端**安装**身份”，跨工作区、跨连接持久；
//! 放进 `<workspace>/.whcode` 会让同一台机器在切换仓库时变成两个身份，与上游语义不符。
//!
//! 文件内容刻意最简：单行明文标识符（不做 JSON，减少解析面与损坏可能）。损坏或越界
//! 由 [`whcode_app::input_client::load_or_generate`] 覆盖重写，本模块只负责原样读写。

use std::fs;
use std::path::PathBuf;

use whcode_app::input_client::{ClientIdStorage, storage_error};
use whcode_domain::MAX_CLIENT_ID_LEN;
use whcode_domain::WhError;

/// 身份文件名（用户级配置目录下）。
pub(crate) const CLIENT_ID_FILE: &str = "input-client-id";

/// 读取上限：合法值最大 [`MAX_CLIENT_ID_LEN`]，再留少量余量容忍行尾空白；
/// 超出即视为损坏，避免把异常大文件读进内存。
pub(crate) const CLIENT_ID_FILE_MAX_BYTES: u64 = (MAX_CLIENT_ID_LEN + 8) as u64;

/// 用户级配置目录下的身份存储。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UserConfigClientIdStorage {
    path: PathBuf,
}

impl UserConfigClientIdStorage {
    /// 在用户级配置目录下构造；目录不可用时返回错误（调用方据此退回匿名，不伪造）。
    ///
    /// # Errors
    ///
    /// `WHCODE_CONFIG_DIR` 或平台默认目录都不可用时返回 `invalid_state`。
    pub(crate) fn new() -> Result<Self, WhError> {
        let dir = whcode_platform::paths::user_config_dir()
            .ok_or_else(|| storage_error("配置目录不可用"))?;
        Ok(Self::at(dir))
    }

    /// 在指定目录下构造（测试与显式覆盖用）。
    #[must_use]
    pub(crate) fn at(dir: PathBuf) -> Self {
        Self {
            path: dir.join(CLIENT_ID_FILE),
        }
    }

    /// 文件路径（诊断与测试用；不进入日志正文）。
    #[cfg(test)]
    #[must_use]
    pub(crate) fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl ClientIdStorage for UserConfigClientIdStorage {
    fn read_raw(&self) -> Result<Option<String>, WhError> {
        let metadata = match fs::metadata(&self.path) {
            Ok(metadata) => metadata,
            // 不存在是“尚未生成”，不是错误——由裁决层决定生成。
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(storage_error(&format!("读取失败：{err}"))),
        };
        if metadata.len() > CLIENT_ID_FILE_MAX_BYTES {
            // 不读内容：超大文件视为损坏，交给裁决层覆盖。原始内容不进错误消息。
            return Ok(Some(String::new()));
        }
        let raw = fs::read_to_string(&self.path)
            .map_err(|err| storage_error(&format!("读取失败：{err}")))?;
        Ok(Some(raw.trim().to_string()))
    }

    fn write_raw(&self, raw: &str) -> Result<(), WhError> {
        let Some(parent) = self.path.parent() else {
            return Err(storage_error("路径无父目录"));
        };
        fs::create_dir_all(parent).map_err(|err| storage_error(&format!("创建目录失败：{err}")))?;
        // 单行＋LF：与仓库文本规范一致，且避免 CRLF 造成下次读取带 `\r`。
        fs::write(&self.path, format!("{raw}\n"))
            .map_err(|err| storage_error(&format!("写入失败：{err}")))?;
        Ok(())
    }
}

/// 系统随机源（`std` 不公开随机接口，用 std 的哈希种子生成器作为来源）。
///
/// `RandomState` 的种子来自操作系统熵池且对每个实例不同；用它派生字节不引入新依赖，
/// 也不需要 `unsafe`。用途仅为对用户不可预测的安装标识，不用于密码学密钥。
pub(crate) struct OsRandom;

impl whcode_app::input_client::ClientIdRandom for OsRandom {
    fn fill(&self, out: &mut [u8]) {
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};

        for chunk in out.chunks_mut(8) {
            // 每个实例一个新的随机种子；同一进程内多次调用也互不相同。
            let mut hasher = RandomState::new().build_hasher();
            hasher.write_u64(0);
            let hash = hasher.finish().to_le_bytes();
            for (target, source) in chunk.iter_mut().zip(hash.iter()) {
                *target = *source;
            }
        }
    }
}

/// 本进程的客户端安装身份（进程内只求值一次）。
///
/// 用 [`std::sync::OnceLock`] 缓存：首装生成后整个进程复用同一值，不每轮读写磁盘，
/// 也不引入常驻线程。目录不可用或读写失败时返回 `None`（匿名路径）——**不伪造**、
/// 不用连接身份或地址代填；失败原因只在启动诊断里出现，不含任何值。
#[must_use]
pub(crate) fn local_client_id() -> Option<whcode_domain::InputClientId> {
    static CELL: std::sync::OnceLock<Option<whcode_domain::InputClientId>> =
        std::sync::OnceLock::new();
    CELL.get_or_init(|| {
        let storage = match UserConfigClientIdStorage::new() {
            Ok(storage) => storage,
            Err(_) => return None,
        };
        match whcode_app::input_client::load_or_generate(&storage, &OsRandom) {
            Ok(outcome) => whcode_app::input_client::envelope_client_id(&outcome),
            Err(_) => None,
        }
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_app::input_client::{
        ClientIdInvalidReason, ClientIdLoadOutcome, ClientIdRandom, load_or_generate,
    };

    struct FixedRandom(Box<[u8]>);

    impl ClientIdRandom for FixedRandom {
        fn fill(&self, out: &mut [u8]) {
            for (index, byte) in out.iter_mut().enumerate() {
                *byte = self.0[index % self.0.len()];
            }
        }
    }

    fn temp_dir(_tag: &str) -> PathBuf {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-client-id").expect("创建临时目录");
        let _cleanup = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("临时目录");
        dir
    }

    /// 首装写入单行值；再次载入复用同一值（不重写）。
    #[test]
    fn writes_once_then_reuses() {
        let dir = temp_dir("reuse");
        let storage = UserConfigClientIdStorage::at(dir.clone());
        let random = FixedRandom(vec![0x42].into_boxed_slice());

        let first = load_or_generate(&storage, &random).expect("首次");
        assert!(first.regenerated());
        let text = fs::read_to_string(storage.path()).expect("读文件");
        assert!(text.ends_with('\n'), "单行 LF 结尾");
        assert_eq!(text.lines().count(), 1, "只写一行");

        let second = load_or_generate(&storage, &random).expect("再次");
        assert!(!second.regenerated(), "必须复用");
        assert_eq!(second.client_id(), first.client_id());

        let _cleanup = fs::remove_dir_all(&dir);
    }

    /// 超大文件不读内容，直接判为损坏并覆盖（有界读取）。
    #[test]
    fn oversized_file_is_treated_as_malformed_without_reading() {
        let dir = temp_dir("oversized");
        let storage = UserConfigClientIdStorage::at(dir.clone());
        fs::write(storage.path(), "x".repeat(4096)).expect("造损坏文件");

        let outcome =
            load_or_generate(&storage, &FixedRandom(vec![7].into_boxed_slice())).expect("载入");
        assert!(
            matches!(
                outcome,
                ClientIdLoadOutcome::Regenerated {
                    reason: ClientIdInvalidReason::Malformed,
                    ..
                }
            ),
            "{outcome:?}"
        );
        let repaired = fs::read_to_string(storage.path()).expect("读文件");
        assert!(repaired.trim().len() <= MAX_CLIENT_ID_LEN, "覆盖后有界");

        let _cleanup = fs::remove_dir_all(&dir);
    }

    /// 带行尾空白的合法值被裁剪后复用（不因格式细节换身份）。
    #[test]
    fn trailing_whitespace_is_trimmed_and_value_reused() {
        let dir = temp_dir("trim");
        let storage = UserConfigClientIdStorage::at(dir.clone());
        fs::write(storage.path(), "web-1  \n\n").expect("写文件");
        let outcome =
            load_or_generate(&storage, &FixedRandom(vec![9].into_boxed_slice())).expect("载入");
        assert!(!outcome.regenerated(), "裁剪后合法必须复用");
        assert_eq!(outcome.client_id().as_str(), "web-1");

        let _cleanup = fs::remove_dir_all(&dir);
    }

    /// `OsRandom` 两次填充互不相同，且生成的标识合法。
    #[test]
    fn os_random_produces_distinct_bytes_and_valid_identity() {
        let first = whcode_app::input_client::generate(&OsRandom).expect("生成");
        let second = whcode_app::input_client::generate(&OsRandom).expect("生成");
        assert_ne!(first.as_str(), second.as_str(), "两次生成必须不同");
        assert_eq!(
            first.as_str().len(),
            whcode_app::input_client::CLIENT_ID_RANDOM_BYTES * 2
        );
    }
}
