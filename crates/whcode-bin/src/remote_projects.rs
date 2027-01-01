//! 远程项目注册表的用户级持久化（T467／ADR-127）。
//!
//! 文件位于**用户配置目录**（`WHCODE_CONFIG_DIR` 或平台用户配置根；工作区之外）：
//! 项目列表必须跨工作区、跨重启存在，而工作区文件可被仓库作者控制，属供应链面
//! （ADR-125 同类）。读取有界（≤ [`MAX_PERSIST_FILE_BYTES`]），写入原子（临时文件＋
//! rename），缺失即空注册表（正确的空），损坏即显式错误（不静默重置）。

use std::path::{Path, PathBuf};

use whcode_app::remote::{MAX_PERSIST_FILE_BYTES, PersistedRemoteProjects};
use whcode_domain::WhError;

/// 文件名（用户配置目录下）。
pub(crate) const FILE_NAME: &str = "remote-projects.json";

/// 远程项目注册表存储（单一文件；装配根构造）。
pub(crate) struct RemoteProjectStore {
    path: PathBuf,
}

impl RemoteProjectStore {
    /// 用户配置目录下的标准文件（`WHCODE_CONFIG_DIR` 可重定向，便于测试与便携模式）。
    ///
    /// # Errors
    ///
    /// 用户配置目录不可用时返回 [`WhError`]（装配缺口显式失败）。
    pub(crate) fn for_user_config() -> Result<Self, WhError> {
        let dir = whcode_platform::paths::user_config_dir().ok_or_else(|| {
            WhError::invalid_state("用户配置目录不可用：无法定位远程项目注册表（FR-837）")
        })?;
        Ok(Self {
            path: dir.join(FILE_NAME),
        })
    }

    /// 显式路径（仅测试：生产一律走用户配置目录）。
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_path(path: PathBuf) -> Self {
        Self { path }
    }

    /// 文件路径（诊断与错误消息）。
    #[must_use]
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// 读取注册表：缺失＝空（正确的空）；损坏／超限／字段非法显式错误。
    ///
    /// # Errors
    ///
    /// 超限、JSON 解析失败或字段非法（`to_registry` 校验）时返回 [`WhError`]。
    pub(crate) fn load(&self) -> Result<PersistedRemoteProjects, WhError> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(PersistedRemoteProjects::empty());
            }
            Err(err) => {
                return Err(WhError::invalid_state(format!(
                    "读取远程项目注册表失败（{}）：{err}",
                    self.path.display()
                )));
            }
        };
        if bytes.len() > MAX_PERSIST_FILE_BYTES {
            return Err(WhError::invalid_state(format!(
                "远程项目注册表超过 {MAX_PERSIST_FILE_BYTES} 字节上限（{}）：请检查文件",
                self.path.display()
            )));
        }
        let parsed: PersistedRemoteProjects = serde_json::from_slice(&bytes).map_err(|err| {
            WhError::invalid_state(format!(
                "远程项目注册表解析失败（{}）：{err}",
                self.path.display()
            ))
        })?;
        parsed.to_registry().map(|_| parsed)
    }

    /// 原子写入（先校验再落盘；临时文件＋rename）。
    ///
    /// 写入面由后续项目行批次（添加／删除／重排）接入；当前生产路径只有只读列举，
    /// 故非测试构建下标记未用（与本仓 `spec.rs`／`config.rs` 惯例一致）。
    ///
    /// # Errors
    ///
    /// 校验失败、目录创建失败或写盘失败时返回 [`WhError`]。
    #[allow(
        dead_code,
        reason = "写入面由后续项目行批次接入；当前生产路径只有只读列举，save 仅测试往返使用"
    )]
    pub(crate) fn save(&self, registry: &PersistedRemoteProjects) -> Result<(), WhError> {
        // 先走裁决校验（同一份规则），再生成落盘内容。
        let validated = registry.to_registry()?;
        let persisted = PersistedRemoteProjects::from_registry(&validated);
        let data = serde_json::to_vec_pretty(&persisted)
            .map_err(|err| WhError::internal(format!("远程项目注册表序列化失败：{err}")))?;
        if data.len() > MAX_PERSIST_FILE_BYTES {
            return Err(WhError::internal(format!(
                "远程项目注册表序列化后超过 {MAX_PERSIST_FILE_BYTES} 字节上限"
            )));
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| {
                WhError::invalid_state(format!("创建远程项目配置目录失败：{err}"))
            })?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, &data)
            .map_err(|err| WhError::internal(format!("写入远程项目注册表失败：{err}")))?;
        std::fs::rename(&tmp, &self.path)
            .map_err(|err| WhError::internal(format!("替换远程项目注册表失败：{err}")))?;
        Ok(())
    }

    /// 恢复为空注册表。
    ///
    /// 同 [`Self::save`]：写入面待项目行批次接入，当前仅测试调用。
    ///
    /// # Errors
    ///
    /// 写入失败时返回 [`WhError`]。
    #[allow(
        dead_code,
        reason = "恢复空注册表仅供测试与后续项目行批次使用；当前生产路径不调用"
    )]
    pub(crate) fn reset(&self) -> Result<(), WhError> {
        self.save(&PersistedRemoteProjects::empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_app::remote::{
        PERSIST_SCHEMA_VERSION, RemoteDeviceEntry, RemoteProjectEntry, RemoteProjectKind,
        RemoteProjectRegistry,
    };

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            whcode_platform::testing::temp_dir_path("whcode-remote-tests").expect("创建临时目录");
        std::fs::create_dir_all(&dir).expect("目录");
        dir.join(format!("{name}.json"))
    }

    fn sample() -> PersistedRemoteProjects {
        let mut registry = RemoteProjectRegistry::empty();
        registry
            .add_project(RemoteProjectEntry {
                id: "p1".to_string(),
                name: "应用".to_string(),
                kind: RemoteProjectKind::Ssh,
                host_fingerprint: "SHA256:aaa".to_string(),
                path: "/srv/app".to_string(),
                order: 1,
                last_opened_us: 5,
                last_seen_us: Some(7),
            })
            .expect("项目");
        registry
            .upsert_device(RemoteDeviceEntry {
                kind: RemoteProjectKind::Ssh,
                host_fingerprint: "SHA256:aaa".to_string(),
                name: "服务器".to_string(),
                last_seen_us: Some(7),
            })
            .expect("设备");
        PersistedRemoteProjects::from_registry(&registry)
    }

    #[test]
    fn missing_file_is_empty_and_reset_roundtrip() {
        let path = temp_path("missing");
        let _cleanup = std::fs::remove_file(&path);
        let store = RemoteProjectStore::with_path(path.clone());
        assert_eq!(
            store.load().expect("缺失即空"),
            PersistedRemoteProjects::empty(),
            "缺失是正确的空"
        );

        let persisted = sample();
        store.save(&persisted).expect("写入");
        assert_eq!(store.load().expect("读取"), persisted, "往返保真");
        store.reset().expect("恢复空");
        assert_eq!(
            store.load().expect("读回"),
            PersistedRemoteProjects::empty()
        );
        let _cleanup = std::fs::remove_file(&path);
    }

    #[test]
    fn corrupt_file_is_explicit_error_not_silent_reset() {
        let path = temp_path("corrupt");
        std::fs::write(&path, b"{ not json").expect("写坏文件");
        let store = RemoteProjectStore::with_path(path.clone());
        let err = store.load().expect_err("损坏必须显式失败");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState, "{err}");
        assert!(
            err.message.contains("解析失败"),
            "损坏原因必须可诊断：{err}"
        );
        let _cleanup = std::fs::remove_file(&path);
    }

    #[test]
    fn save_rejects_invalid_registry_before_touching_disk() {
        let path = temp_path("invalid");
        let _cleanup = std::fs::remove_file(&path);
        let store = RemoteProjectStore::with_path(path.clone());
        let mut bad = PersistedRemoteProjects::empty();
        bad.schema_version = PERSIST_SCHEMA_VERSION + 1;
        let err = store.save(&bad).expect_err("版本不符不落盘");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState, "{err}");
        assert!(err.message.contains("版本不受支持"), "{err}");
        assert!(!path.exists(), "校验失败不得创建文件");
        let _cleanup = std::fs::remove_file(&path);
    }
}
