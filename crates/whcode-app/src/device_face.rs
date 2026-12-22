//! # 浏览器／CUA 设备权限面（T453／FR-824／ADR-112）
//!
//! **默认拒绝**：浏览器、CUA 与设备模拟器三项能力初始全部未授权；只有显式
//! [`DevicePermissions::grant`] 之后 [`DevicePermissions::require`] 才通过，
//! [`DevicePermissions::revoke`] 立即生效。授权为进程内状态（不落库、不跨会话继承），
//! 设备执行后端尚未实现——未授权路径先被本门阻断。
//!
//! 默认安装不含任何设备控制组件（[`installed_device_components`] 为空），
//! 设备模拟器不会随安装进入。

use whcode_domain::{ErrorCode, WhError};

/// 设备能力（闭集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceCapability {
    /// 浏览器自动化。
    Browser,
    /// 计算机使用（Computer Use Agent）。
    Cua,
    /// 设备模拟器。
    DeviceSimulator,
}

impl DeviceCapability {
    /// 全部能力（固定三项，顺序稳定）。
    pub const ALL: [Self; 3] = [Self::Browser, Self::Cua, Self::DeviceSimulator];

    /// 契约字符串。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Browser => "browser",
            Self::Cua => "cua",
            Self::DeviceSimulator => "device_simulator",
        }
    }
}

/// 默认安装的设备控制组件（空：不含设备控制）。
pub const DEFAULT_INSTALLED_DEVICE_COMPONENTS: [&str; 0] = [];

/// 默认安装包含的设备控制组件。
#[must_use]
pub fn installed_device_components() -> &'static [&'static str] {
    &DEFAULT_INSTALLED_DEVICE_COMPONENTS
}

/// 设备权限状态（三槽固定数组，无动态增长）。
///
/// `grants[i]` 为 `Some(授权时间)` 表示第 `i` 项能力已显式授权。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicePermissions {
    grants: [Option<u64>; 3],
}

impl Default for DevicePermissions {
    fn default() -> Self {
        Self::new()
    }
}

impl DevicePermissions {
    /// 全新状态：三项全部未授权（默认拒绝）。
    #[must_use]
    pub const fn new() -> Self {
        Self { grants: [None; 3] }
    }

    const fn slot(capability: DeviceCapability) -> usize {
        match capability {
            DeviceCapability::Browser => 0,
            DeviceCapability::Cua => 1,
            DeviceCapability::DeviceSimulator => 2,
        }
    }

    /// 是否已授权。
    #[must_use]
    pub const fn is_granted(&self, capability: DeviceCapability) -> bool {
        self.grants[Self::slot(capability)].is_some()
    }

    /// 授权时间（未授权为 `None`）。
    #[must_use]
    pub const fn granted_at(&self, capability: DeviceCapability) -> Option<u64> {
        self.grants[Self::slot(capability)]
    }

    /// 显式授权（覆盖旧时间戳；不隐含其他能力）。
    pub fn grant(&mut self, capability: DeviceCapability, now_ms: u64) {
        self.grants[Self::slot(capability)] = Some(now_ms);
    }

    /// 撤销授权；返回此前是否已授权。撤销立即生效。
    pub fn revoke(&mut self, capability: DeviceCapability) -> bool {
        let slot = Self::slot(capability);
        let previous = self.grants[slot].take();
        previous.is_some()
    }

    /// 校验授权；未授权返回 `permission_denied`（不可重试）。
    ///
    /// # Errors
    ///
    /// 能力未授权时返回 [`WhError`]，消息含能力名与 `device_not_granted` 稳定码。
    pub fn require(&self, capability: DeviceCapability) -> Result<(), WhError> {
        if self.is_granted(capability) {
            return Ok(());
        }
        Err(WhError::new(
            ErrorCode::PermissionDenied,
            format!("device_not_granted: {} 未显式授权", capability.as_str()),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_deny_for_every_capability() {
        let permissions = DevicePermissions::new();
        for capability in DeviceCapability::ALL {
            assert!(!permissions.is_granted(capability));
            let error = permissions.require(capability).expect_err("默认拒绝");
            assert_eq!(error.code, ErrorCode::PermissionDenied);
            assert!(error.to_string().contains("device_not_granted"));
        }
    }

    #[test]
    fn explicit_grant_unlocks_only_that_capability() {
        let mut permissions = DevicePermissions::new();
        permissions.grant(DeviceCapability::Browser, 42);
        assert!(permissions.require(DeviceCapability::Browser).is_ok());
        assert_eq!(permissions.granted_at(DeviceCapability::Browser), Some(42));
        assert_eq!(
            permissions
                .require(DeviceCapability::Cua)
                .expect_err("授权浏览器不隐含 CUA")
                .code,
            ErrorCode::PermissionDenied,
            "授权浏览器不隐含 CUA"
        );
        assert_eq!(
            permissions
                .require(DeviceCapability::DeviceSimulator)
                .expect_err("未授权能力必须拒绝")
                .code,
            ErrorCode::PermissionDenied
        );
    }

    #[test]
    fn revoke_takes_effect_immediately_and_is_idempotent() {
        let mut permissions = DevicePermissions::new();
        permissions.grant(DeviceCapability::Cua, 7);
        assert!(permissions.revoke(DeviceCapability::Cua));
        assert_eq!(
            permissions
                .require(DeviceCapability::Cua)
                .expect_err("撤销后必须立即拒绝")
                .code,
            ErrorCode::PermissionDenied
        );
        assert!(
            !permissions.revoke(DeviceCapability::Cua),
            "重复撤销返回 false"
        );
        assert_eq!(permissions.granted_at(DeviceCapability::Cua), None);
    }

    #[test]
    fn default_install_excludes_device_controls() {
        assert!(installed_device_components().is_empty());
        assert!(
            !installed_device_components().contains(&"device_simulator"),
            "设备模拟器不得随默认安装进入"
        );
        assert_eq!(DeviceCapability::ALL.len(), 3, "能力面固定三项，无动态增长");
    }

    #[test]
    fn capability_names_are_stable_contracts() {
        assert_eq!(DeviceCapability::Browser.as_str(), "browser");
        assert_eq!(DeviceCapability::Cua.as_str(), "cua");
        assert_eq!(
            DeviceCapability::DeviceSimulator.as_str(),
            "device_simulator"
        );
    }
}
