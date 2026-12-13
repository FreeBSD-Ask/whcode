//! # 远程项目连接状态机（FR-837／TB-17）
//!
//! 五态固定：`connected`／`disconnected`／`reconnecting`／`failed`／`unknown`。
//! 断连后自动恢复，保留最后可见事件游标与位置；恢复耗尽停在 `failed` 并给出**实际**
//! 尝试次数与原因，不静默丢帧，也不把未知写成正常。
//!
//! 边界：本模块只做状态与计数（纯内存、不建线程、不触网络）；真实 SSH／Server 通道、
//! 项目目录与图标渲染由 Host 接线（未取得，登记在 T467）。项目／设备注册表（ADR-127）
//! 也在此模块：类型、身份键、顺序与上限裁决；文件读写由装配根负责。

use whcode_domain::WhError;

/// 默认自动恢复尝试上限。
pub const MAX_RECONNECT_ATTEMPTS: u32 = 3;

/// 硬上限（配置超过即钳制）。
pub const MAX_ATTEMPTS_CAP: u32 = 10;

/// 单条失败原因的字符上限（展示有界）。
pub const MAX_ERROR_CHARS: usize = 200;

/// 五态（稳定码见 [`RemoteProjectState::as_str`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteProjectState {
    /// 已连接。
    Connected,
    /// 已断开（尚未开始或已停止自动恢复）。
    Disconnected,
    /// 重连中（含自动恢复与首次握手）。
    Reconnecting,
    /// 自动恢复耗尽，停在失败。
    Failed,
    /// 未知（证据不足；显式标注，不推测为正常）。
    Unknown,
}

impl RemoteProjectState {
    /// 稳定码（UI 与 JSON 共用）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
            Self::Reconnecting => "reconnecting",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }

    /// 是否在线（只有已连接算在线）。
    #[must_use]
    pub const fn is_online(self) -> bool {
        matches!(self, Self::Connected)
    }
}

/// 一个远程项目的连接状态与恢复计数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteProjectConnection {
    state: RemoteProjectState,
    attempts: u32,
    max_attempts: u32,
    last_error: Option<String>,
    cursor: Option<u64>,
    visible_anchor: Option<String>,
}

fn bounded_reason(reason: &str) -> String {
    let single_line: String = reason
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    single_line.trim().chars().take(MAX_ERROR_CHARS).collect()
}

impl RemoteProjectConnection {
    /// 初始为未知态（尚未握手）；`max_attempts` 钳在 1..=[`MAX_ATTEMPTS_CAP`]。
    #[must_use]
    pub fn new(max_attempts: u32) -> Self {
        Self {
            state: RemoteProjectState::Unknown,
            attempts: 0,
            max_attempts: max_attempts.clamp(1, MAX_ATTEMPTS_CAP),
            last_error: None,
            cursor: None,
            visible_anchor: None,
        }
    }

    /// 默认上限（[`MAX_RECONNECT_ATTEMPTS`]）。
    #[must_use]
    pub fn with_defaults() -> Self {
        Self::new(MAX_RECONNECT_ATTEMPTS)
    }

    /// 当前状态。
    #[must_use]
    pub fn state(&self) -> RemoteProjectState {
        self.state
    }

    /// 已失败的自动恢复次数（成功后清零）。
    #[must_use]
    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// 自动恢复上限。
    #[must_use]
    pub fn max_attempts(&self) -> u32 {
        self.max_attempts
    }

    /// 最近一次失败原因（有界、已去控制字符）。
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// 最后可见事件游标（重连后从这里补齐）。
    #[must_use]
    pub fn cursor(&self) -> Option<u64> {
        self.cursor
    }

    /// 最后可见位置（会话／行身份；重连后保持）。
    #[must_use]
    pub fn visible_anchor(&self) -> Option<&str> {
        self.visible_anchor.as_deref()
    }

    /// 握手或重连成功：回到已连接，计数与错误清零；游标与位置保留。
    pub fn on_connected(&mut self) {
        self.state = RemoteProjectState::Connected;
        self.attempts = 0;
        self.last_error = None;
    }

    /// 连接中断：进入重连中，保留游标与位置，记录有界原因。
    pub fn on_disconnected(&mut self, reason: &str) {
        self.state = RemoteProjectState::Reconnecting;
        self.last_error = Some(bounded_reason(reason));
    }

    /// 一次恢复尝试失败：计数加一；达到上限转失败，否则继续重连。
    pub fn on_attempt_failed(&mut self, reason: &str) -> RemoteProjectState {
        self.attempts = self.attempts.saturating_add(1);
        self.last_error = Some(bounded_reason(reason));
        self.state = if self.attempts >= self.max_attempts {
            RemoteProjectState::Failed
        } else {
            RemoteProjectState::Reconnecting
        };
        self.state
    }

    /// 收到一条事件：推进游标并更新最后可见位置。
    pub fn on_event(&mut self, seq: u64, anchor: &str) {
        self.cursor = Some(self.cursor.map_or(seq, |current| current.max(seq)));
        if !anchor.is_empty() {
            self.visible_anchor = Some(anchor.to_string());
        }
    }

    /// 证据不足：显式未知（不保留“上次看起来正常”的推测）。
    pub fn on_unknown(&mut self) {
        self.state = RemoteProjectState::Unknown;
    }

    /// 用户手动重试：失败／未知／已断开可重试，计数清零后进入重连中。
    ///
    /// 已连接或重连中重复点击返回 `false`（不打断在途恢复）。
    pub fn retry(&mut self) -> bool {
        match self.state {
            RemoteProjectState::Failed
            | RemoteProjectState::Unknown
            | RemoteProjectState::Disconnected => {
                self.state = RemoteProjectState::Reconnecting;
                self.attempts = 0;
                true
            }
            RemoteProjectState::Connected | RemoteProjectState::Reconnecting => false,
        }
    }

    /// 失败摘要：只在失败态给出实际次数与原因（不写“无限重试”）。
    #[must_use]
    pub fn failure_summary(&self) -> Option<String> {
        if self.state != RemoteProjectState::Failed {
            return None;
        }
        let reason = self.last_error.as_deref().unwrap_or("unknown");
        Some(format!(
            "自动恢复已在第 {}/{} 次尝试后停止：{reason}",
            self.attempts, self.max_attempts
        ))
    }
}

/// 项目条目的数量上限（超出显式拒绝，不截断后静默接受）。
pub const MAX_PROJECTS: usize = 128;

/// 设备条目的数量上限。
pub const MAX_DEVICES: usize = 64;

/// 展示名与标识的字符上限。
pub const MAX_NAME_CHARS: usize = 128;

/// 路径的字符上限。
pub const MAX_PATH_CHARS: usize = 1024;

/// 主机指纹／实例标识的字符上限。
pub const MAX_FINGERPRINT_CHARS: usize = 128;

/// 注册表 schema 版本。
pub const PERSIST_SCHEMA_VERSION: u32 = 1;

/// 注册表文件字节上限（读取与写入两侧都校验）。
pub const MAX_PERSIST_FILE_BYTES: usize = 64 * 1024;

/// 新增条目时的顺序步长（稀疏整数，留出重排空间）。
pub const ORDER_STEP: i64 = 1024;

/// 项目通道类型（闭集；新增通道须修订 ADR-127）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteProjectKind {
    /// 本地工作区。
    Local,
    /// SSH 远程目录。
    Ssh,
    /// Direct Server 远端。
    Server,
}

impl RemoteProjectKind {
    /// 稳定码（JSON 与界面共用）。
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Ssh => "ssh",
            Self::Server => "server",
        }
    }

    /// 是否为远程通道（远程条目必须有主机指纹，本地必须为空）。
    #[must_use]
    pub const fn is_remote(self) -> bool {
        !matches!(self, Self::Local)
    }
}

/// 项目身份键：设备指纹参与判等，展示名不参与（ADR-127 §2.2）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectKey {
    /// 通道类型。
    pub kind: RemoteProjectKind,
    /// 主机密钥指纹或 Server 实例标识（本地为空）。
    pub host_fingerprint: String,
    /// 规范化绝对路径。
    pub path: String,
}

/// 一个已保存的项目条目。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RemoteProjectEntry {
    /// 稳定条目标识（本机生成，唯一）。
    pub id: String,
    /// 展示名（不参与判等）。
    pub name: String,
    /// 通道类型。
    pub kind: RemoteProjectKind,
    /// 主机密钥指纹或 Server 实例标识（本地为空）。
    pub host_fingerprint: String,
    /// 规范化绝对路径。
    pub path: String,
    /// 全局顺序（稀疏整数，与连接状态无关）。
    pub order: i64,
    /// 最近打开时间（微秒）。
    pub last_opened_us: u64,
    /// 设备最近在线时间（微秒；仅展示，不是健康判定）。
    #[serde(default)]
    pub last_seen_us: Option<u64>,
}

impl RemoteProjectEntry {
    /// 身份键。
    #[must_use]
    pub fn key(&self) -> ProjectKey {
        ProjectKey {
            kind: self.kind,
            host_fingerprint: self.host_fingerprint.trim().to_string(),
            path: self.path.trim().to_string(),
        }
    }

    /// 字段校验（有界、闭集、指纹与通道一致、路径无回退段）。
    ///
    /// # Errors
    ///
    /// 任一字段越界或自相矛盾时返回 [`WhError`]。
    pub fn validate(&self) -> Result<(), WhError> {
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        };
        if !bounded(&self.id, MAX_NAME_CHARS) {
            return Err(WhError::invalid_state("项目条目标识为空或超长"));
        }
        if !bounded(&self.name, MAX_NAME_CHARS) {
            return Err(WhError::invalid_state("项目展示名为空、含控制字符或超长"));
        }
        if !bounded(&self.path, MAX_PATH_CHARS) {
            return Err(WhError::invalid_state("项目路径为空、含控制字符或超长"));
        }
        if self.kind.is_remote() {
            if !bounded(&self.host_fingerprint, MAX_FINGERPRINT_CHARS) {
                return Err(WhError::invalid_state(
                    "远程项目必须给出主机指纹或实例标识（≤128 字符）",
                ));
            }
            if self.path.split(['/', '\\']).any(|part| part == "..") {
                return Err(WhError::invalid_state("远程项目路径不得包含 .. 回退段"));
            }
        } else if !self.host_fingerprint.trim().is_empty() {
            return Err(WhError::invalid_state("本地项目不得携带主机指纹"));
        }
        if self.order <= 0 {
            return Err(WhError::invalid_state("项目顺序必须为正整数"));
        }
        Ok(())
    }
}

/// 一台设备的登记（仅公开定位信息；不含任何凭据）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RemoteDeviceEntry {
    /// 通道类型（设备只能是 `ssh`／`server`）。
    pub kind: RemoteProjectKind,
    /// 主机密钥指纹或 Server 实例标识。
    pub host_fingerprint: String,
    /// 展示名（不参与判等）。
    pub name: String,
    /// 最近在线时间（微秒；仅展示）。
    #[serde(default)]
    pub last_seen_us: Option<u64>,
}

impl RemoteDeviceEntry {
    /// 字段校验。
    ///
    /// # Errors
    ///
    /// 通道不是远程、指纹或名称为空／超长时返回 [`WhError`]。
    pub fn validate(&self) -> Result<(), WhError> {
        if !self.kind.is_remote() {
            return Err(WhError::invalid_state("设备条目只能是 ssh 或 server 通道"));
        }
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty()
                && value.chars().count() <= max
                && !value.chars().any(char::is_control)
        };
        if !bounded(&self.host_fingerprint, MAX_FINGERPRINT_CHARS) {
            return Err(WhError::invalid_state("设备指纹为空、含控制字符或超长"));
        }
        if !bounded(&self.name, MAX_NAME_CHARS) {
            return Err(WhError::invalid_state("设备名为空、含控制字符或超长"));
        }
        Ok(())
    }
}

/// 项目与设备的注册表（纯内存裁决；持久化由装配根负责）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteProjectRegistry {
    projects: Vec<RemoteProjectEntry>,
    devices: Vec<RemoteDeviceEntry>,
}

impl RemoteProjectRegistry {
    /// 空注册表（正确的空：尚未保存过项目）。
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// 从已读取的条目构造并全量校验（持久化读入路径；顺序按 `order` 稳定排序）。
    ///
    /// # Errors
    ///
    /// 超出数量上限、字段非法、`id`／身份键／设备键重复时返回 [`WhError`]。
    pub fn from_entries(
        mut projects: Vec<RemoteProjectEntry>,
        mut devices: Vec<RemoteDeviceEntry>,
    ) -> Result<Self, WhError> {
        if projects.len() > MAX_PROJECTS {
            return Err(WhError::invalid_state(format!(
                "项目条目超过 {MAX_PROJECTS} 条上限"
            )));
        }
        if devices.len() > MAX_DEVICES {
            return Err(WhError::invalid_state(format!(
                "设备条目超过 {MAX_DEVICES} 条上限"
            )));
        }
        for (index, entry) in projects.iter().enumerate() {
            entry.validate()?;
            if projects[..index].iter().any(|other| other.id == entry.id) {
                return Err(WhError::invalid_state("项目条目标识重复"));
            }
            if projects[..index]
                .iter()
                .any(|other| other.key() == entry.key())
            {
                return Err(WhError::invalid_state("项目身份键重复（同设备同路径）"));
            }
        }
        for (index, device) in devices.iter().enumerate() {
            device.validate()?;
            if devices[..index].iter().any(|other| {
                other.kind == device.kind && other.host_fingerprint == device.host_fingerprint
            }) {
                return Err(WhError::invalid_state("设备条目重复（同通道同指纹）"));
            }
        }
        projects.sort_by(|left, right| {
            left.order
                .cmp(&right.order)
                .then_with(|| left.id.cmp(&right.id))
        });
        devices.sort_by(|left, right| left.host_fingerprint.cmp(&right.host_fingerprint));
        Ok(Self { projects, devices })
    }

    /// 项目条目（按全局顺序稳定排序）。
    #[must_use]
    pub fn projects(&self) -> &[RemoteProjectEntry] {
        &self.projects
    }

    /// 设备条目。
    #[must_use]
    pub fn devices(&self) -> &[RemoteDeviceEntry] {
        &self.devices
    }

    /// 按标识取项目。
    #[must_use]
    pub fn project(&self, id: &str) -> Option<&RemoteProjectEntry> {
        self.projects.iter().find(|entry| entry.id == id)
    }

    /// 新增项目：同身份键已存在时返回既有条目（幂等），否则校验后追加并分配顺序。
    ///
    /// # Errors
    ///
    /// 字段非法、数量超限或标识重复（不同身份却复用了同一 `id`）时返回 [`WhError`]。
    pub fn add_project(
        &mut self,
        mut entry: RemoteProjectEntry,
    ) -> Result<RemoteProjectEntry, WhError> {
        if let Some(existing) = self
            .projects
            .iter()
            .find(|other| other.key() == entry.key())
            .cloned()
        {
            return Ok(existing);
        }
        entry.validate()?;
        if self.projects.len() >= MAX_PROJECTS {
            return Err(WhError::invalid_state(format!(
                "项目条目超过 {MAX_PROJECTS} 条上限"
            )));
        }
        if self.projects.iter().any(|other| other.id == entry.id) {
            return Err(WhError::invalid_state("项目条目标识重复"));
        }
        entry.order = self.next_order();
        self.projects.push(entry.clone());
        Ok(entry)
    }

    /// 移除项目：只删条目，返回是否命中。
    pub fn remove_project(&mut self, id: &str) -> bool {
        let before = self.projects.len();
        self.projects.retain(|entry| entry.id != id);
        self.projects.len() != before
    }

    /// 记录最近打开时间（单调不回退）。
    pub fn touch_opened(&mut self, id: &str, now_us: u64) -> bool {
        if let Some(entry) = self.projects.iter_mut().find(|entry| entry.id == id) {
            entry.last_opened_us = entry.last_opened_us.max(now_us);
            true
        } else {
            false
        }
    }

    /// 重排项目（`order` 必须为正）；按新顺序稳定排序。
    ///
    /// # Errors
    ///
    /// 标识不存在或 `order` 非正时返回 [`WhError`]。
    pub fn set_order(&mut self, id: &str, order: i64) -> Result<(), WhError> {
        if order <= 0 {
            return Err(WhError::invalid_state("项目顺序必须为正整数"));
        }
        let Some(entry) = self.projects.iter_mut().find(|entry| entry.id == id) else {
            return Err(WhError::invalid_state("项目条目不存在"));
        };
        entry.order = order;
        self.projects.sort_by(|left, right| {
            left.order
                .cmp(&right.order)
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(())
    }

    /// 登记／更新设备（同通道同指纹替换，其余追加）。
    ///
    /// # Errors
    ///
    /// 设备字段非法或数量超限时返回 [`WhError`]。
    pub fn upsert_device(&mut self, device: RemoteDeviceEntry) -> Result<(), WhError> {
        device.validate()?;
        if let Some(existing) = self.devices.iter_mut().find(|other| {
            other.kind == device.kind && other.host_fingerprint == device.host_fingerprint
        }) {
            *existing = device;
            return Ok(());
        }
        if self.devices.len() >= MAX_DEVICES {
            return Err(WhError::invalid_state(format!(
                "设备条目超过 {MAX_DEVICES} 条上限"
            )));
        }
        self.devices.push(device);
        Ok(())
    }

    fn next_order(&self) -> i64 {
        self.projects
            .iter()
            .map(|entry| entry.order)
            .max()
            .unwrap_or(0)
            .saturating_add(ORDER_STEP)
    }
}

/// 用户级注册表文件的内容形态（schema v1；与 [`RemoteProjectRegistry`] 同源往返）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PersistedRemoteProjects {
    /// schema 版本（当前只接受 1）。
    pub schema_version: u32,
    /// 项目条目（按 `order` 排序后落盘）。
    #[serde(default)]
    pub projects: Vec<RemoteProjectEntry>,
    /// 设备条目。
    #[serde(default)]
    pub devices: Vec<RemoteDeviceEntry>,
}

impl PersistedRemoteProjects {
    /// 空注册表（正确的空）。
    #[must_use]
    pub fn empty() -> Self {
        Self {
            schema_version: PERSIST_SCHEMA_VERSION,
            projects: Vec::new(),
            devices: Vec::new(),
        }
    }

    /// 从裁决注册表生成落盘形态（顺序已由注册表保证）。
    #[must_use]
    pub fn from_registry(registry: &RemoteProjectRegistry) -> Self {
        Self {
            schema_version: PERSIST_SCHEMA_VERSION,
            projects: registry.projects().to_vec(),
            devices: registry.devices().to_vec(),
        }
    }

    /// 还原为裁决注册表并校验版本与全部字段。
    ///
    /// # Errors
    ///
    /// 版本不符、字段非法或键重复时返回 [`WhError`]。
    pub fn to_registry(&self) -> Result<RemoteProjectRegistry, WhError> {
        if self.schema_version != PERSIST_SCHEMA_VERSION {
            return Err(WhError::invalid_state(format!(
                "远程项目注册表版本不受支持：{}（期望 {PERSIST_SCHEMA_VERSION}）",
                self.schema_version
            )));
        }
        RemoteProjectRegistry::from_entries(self.projects.clone(), self.devices.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_codes_are_stable_and_only_connected_is_online() {
        let states = [
            (RemoteProjectState::Connected, "connected"),
            (RemoteProjectState::Disconnected, "disconnected"),
            (RemoteProjectState::Reconnecting, "reconnecting"),
            (RemoteProjectState::Failed, "failed"),
            (RemoteProjectState::Unknown, "unknown"),
        ];
        for (state, code) in states {
            assert_eq!(state.as_str(), code);
        }
        assert!(RemoteProjectState::Connected.is_online());
        for state in [
            RemoteProjectState::Disconnected,
            RemoteProjectState::Reconnecting,
            RemoteProjectState::Failed,
            RemoteProjectState::Unknown,
        ] {
            assert!(!state.is_online(), "{} 不算在线", state.as_str());
        }
    }

    #[test]
    fn automatic_recovery_exhausts_with_real_attempt_count() {
        let mut connection = RemoteProjectConnection::new(2);
        assert_eq!(
            connection.state(),
            RemoteProjectState::Unknown,
            "未握手即未知"
        );
        connection.on_event(7, "session:S-1");
        connection.on_connected();
        assert_eq!(connection.state(), RemoteProjectState::Connected);

        connection.on_disconnected("连接被对端关闭");
        assert_eq!(connection.state(), RemoteProjectState::Reconnecting);
        assert_eq!(connection.cursor(), Some(7), "断连保留游标");
        assert_eq!(connection.visible_anchor(), Some("session:S-1"));

        assert_eq!(
            connection.on_attempt_failed("握手超时"),
            RemoteProjectState::Reconnecting
        );
        assert_eq!(
            connection.on_attempt_failed("凭据被拒绝"),
            RemoteProjectState::Failed,
            "达到上限转失败"
        );
        assert_eq!(connection.attempts(), 2);
        let summary = connection.failure_summary().expect("失败摘要");
        assert!(summary.contains("第 2/2 次"), "{summary}");
        assert!(summary.contains("凭据被拒绝"), "{summary}");
    }

    #[test]
    fn success_resets_and_manual_retry_restarts_from_zero() {
        let mut connection = RemoteProjectConnection::new(1);
        connection.on_connected();
        connection.on_disconnected("网络中断");
        connection.on_attempt_failed("超时");
        assert_eq!(connection.state(), RemoteProjectState::Failed);
        assert!(connection.retry(), "失败态可手动重试");
        assert_eq!(connection.state(), RemoteProjectState::Reconnecting);
        assert_eq!(connection.attempts(), 0, "手动重试重新计数");

        connection.on_connected();
        assert_eq!(connection.state(), RemoteProjectState::Connected);
        assert_eq!(connection.attempts(), 0);
        assert_eq!(connection.last_error(), None, "成功清除旧错误");
        assert!(!connection.retry(), "已连接不重试");
    }

    #[test]
    fn reasons_are_bounded_to_one_line() {
        let mut connection = RemoteProjectConnection::new(2);
        connection.on_disconnected(&format!("第一行\n第二行\t{}", "x".repeat(500)));
        let reason = connection.last_error().expect("原因");
        assert!(!reason.contains('\n'), "换行被替换");
        assert!(!reason.contains('\t'), "制表符被替换");
        assert!(reason.chars().count() <= MAX_ERROR_CHARS, "有界");
    }

    fn entry(
        id: &str,
        kind: RemoteProjectKind,
        fingerprint: &str,
        path: &str,
    ) -> RemoteProjectEntry {
        RemoteProjectEntry {
            id: id.to_string(),
            name: id.to_string(),
            kind,
            host_fingerprint: fingerprint.to_string(),
            path: path.to_string(),
            order: 1,
            last_opened_us: 0,
            last_seen_us: None,
        }
    }

    /// T467／ADR-127：身份键含设备指纹，同一路径不同设备是两条项目；
    /// 重复添加幂等返回既有条目。
    #[test]
    fn project_identity_includes_fingerprint_and_duplicates_are_idempotent() {
        let mut registry = RemoteProjectRegistry::empty();
        let first = registry
            .add_project(entry(
                "p1",
                RemoteProjectKind::Ssh,
                "SHA256:aaa",
                "/srv/app",
            ))
            .expect("新增");
        let duplicate = registry
            .add_project(entry(
                "p2",
                RemoteProjectKind::Ssh,
                "SHA256:aaa",
                "/srv/app",
            ))
            .expect("同身份幂等");
        assert_eq!(duplicate.id, first.id, "同身份返回既有条目");
        assert_eq!(registry.projects().len(), 1, "同身份不生成第二条");

        registry
            .add_project(entry(
                "p3",
                RemoteProjectKind::Ssh,
                "SHA256:bbb",
                "/srv/app",
            ))
            .expect("不同指纹是另一条");
        registry
            .add_project(entry("p4", RemoteProjectKind::Local, "", "/srv/app"))
            .expect("本地同名路径是另一条");
        assert_eq!(registry.projects().len(), 3, "指纹与通道参与判等");
        assert_eq!(
            registry
                .projects()
                .iter()
                .map(|entry| entry.order)
                .collect::<Vec<_>>(),
            [ORDER_STEP, ORDER_STEP * 2, ORDER_STEP * 3],
            "新增顺序稀疏且稳定"
        );
    }

    /// T467／ADR-127：连接状态变化不改顺序；移除只删条目；重排后顺序稳定。
    #[test]
    fn order_is_stable_across_removal_and_reorder() {
        let mut registry = RemoteProjectRegistry::empty();
        registry
            .add_project(entry("a", RemoteProjectKind::Local, "", "/a"))
            .expect("a");
        registry
            .add_project(entry("b", RemoteProjectKind::Local, "", "/b"))
            .expect("b");
        let before: Vec<String> = registry
            .projects()
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        assert!(registry.touch_opened("a", 42));
        let after: Vec<String> = registry
            .projects()
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        assert_eq!(before, after, "打开时间变化不改顺序");

        registry.set_order("a", ORDER_STEP * 10).expect("重排");
        assert_eq!(
            registry
                .projects()
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["b", "a"],
            "重排按新 order 稳定排序"
        );
        assert!(registry.remove_project("a"));
        assert!(!registry.remove_project("a"), "重复移除不命中");
        assert_eq!(registry.projects().len(), 1);
    }

    /// T467／ADR-127：字段越界、指纹与通道矛盾、路径回退段与数量上限都显式拒绝。
    #[test]
    fn invalid_entries_are_rejected_explicitly() {
        let mut registry = RemoteProjectRegistry::empty();
        assert!(
            registry
                .add_project(entry("x", RemoteProjectKind::Ssh, "", "/srv/app"))
                .is_err(),
            "远程项目缺指纹拒绝"
        );
        assert!(
            registry
                .add_project(entry("x", RemoteProjectKind::Local, "SHA256:aaa", "/a"))
                .is_err(),
            "本地项目带指纹拒绝"
        );
        assert!(
            registry
                .add_project(entry(
                    "x",
                    RemoteProjectKind::Ssh,
                    "SHA256:aaa",
                    "/srv/../etc"
                ))
                .is_err(),
            "远程路径含回退段拒绝"
        );
        assert!(
            registry
                .add_project(entry("x", RemoteProjectKind::Local, "", "  "))
                .is_err(),
            "空路径拒绝"
        );
        let long_name = "n".repeat(MAX_NAME_CHARS + 1);
        let mut too_long = entry("x", RemoteProjectKind::Local, "", "/a");
        too_long.name = long_name;
        assert!(registry.add_project(too_long).is_err(), "超长名称拒绝");
        assert!(
            registry
                .upsert_device(RemoteDeviceEntry {
                    kind: RemoteProjectKind::Local,
                    host_fingerprint: String::new(),
                    name: "本机".to_string(),
                    last_seen_us: None,
                })
                .is_err(),
            "设备不能是本地通道"
        );
    }

    /// T467／ADR-127：持久化形态往返保真；版本不符与键重复在还原期拒绝。
    #[test]
    fn persisted_registry_roundtrips_and_rejects_bad_input() {
        let mut registry = RemoteProjectRegistry::empty();
        registry
            .add_project(entry("p1", RemoteProjectKind::Server, "inst-1", "/srv/app"))
            .expect("project");
        registry
            .upsert_device(RemoteDeviceEntry {
                kind: RemoteProjectKind::Server,
                host_fingerprint: "inst-1".to_string(),
                name: "dev".to_string(),
                last_seen_us: Some(9),
            })
            .expect("device");
        let persisted = PersistedRemoteProjects::from_registry(&registry);
        let restore = persisted.to_registry().expect("往返");
        assert_eq!(restore, registry, "往返保真");

        let mut bad_version = persisted.clone();
        bad_version.schema_version = PERSIST_SCHEMA_VERSION + 1;
        assert!(bad_version.to_registry().is_err(), "版本不符拒绝");

        let mut duplicate = persisted.clone();
        duplicate
            .projects
            .push(entry("p2", RemoteProjectKind::Server, "inst-1", "/srv/app"));
        assert!(duplicate.to_registry().is_err(), "身份键重复拒绝");
    }
}
