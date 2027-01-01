//! # 工具目录异步缓存（ZA-019；FR-820／T449）
//!
//! [`ToolCatalogCache`] 把每个服务器的 `tools/list` 结果缓存为**有界**的 LRU 表：
//! 容量、单条字节、总字节与 TTL 四重上限；命中时返回克隆，未命中/过期/失效返回
//! `None`。缓存是**显式失效**的：调用方可在配置变更、会话失效或服务器报
//! `notifications/tools/list_changed` 时 [`invalidate`](ToolCatalogCache::invalidate)。
//!
//! “异步”指目录可在握手之外独立填充与消费（后台预取／跨 turn 复用），本类型只
//! 负责**有界、并发安全、失效显式**的存储与读取；装配根经 `LlmContext.mcp_cache`
//! 跨轮共享（ADR-145）。
//!
//! 并发安全：内部 `std::sync::Mutex`（零 `unsafe`）。锁中毒按 miss 处理（fail closed），
//! 不 panic 传染。
//!
//! 设计依据：上游 `tool-catalog-cache.ts`（参考源码快照，commit `82a618d4`）的
//! 容量／字节／TTL 三元上限与 LRU 顺序；本实现以 Rust 重写，不复制其代码（ADR-105
//! 净室）。

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::config::McpServerConfig;
use crate::protocol::McpTool;

/// 服务器 tools/list 的聚合结果。
#[derive(Debug, Clone, PartialEq)]
pub struct McpToolSet {
    /// 全部工具（已按每服务器上限截断）。
    pub tools: Vec<McpTool>,
    /// 是否因上限截断（显式标记，R-05）。
    pub truncated: bool,
}

/// 缓存条目数上限（默认）。
pub const DEFAULT_CAPACITY: usize = 32;

/// 单条目字节上限（默认 2 MiB）。
pub const DEFAULT_MAX_ENTRY_BYTES: usize = 2 * 1024 * 1024;

/// 缓存总字节上限（默认 16 MiB）。
pub const DEFAULT_MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;

/// 条目存活时长（默认 30 分钟）。
pub const DEFAULT_TTL: Duration = Duration::from_secs(30 * 60);

/// 一条缓存记录。
struct Entry {
    tools: Vec<McpTool>,
    truncated: bool,
    bytes: usize,
    published_at: Instant,
}

/// 内部可变状态（受 `Mutex` 保护）。
struct Inner {
    entries: HashMap<String, Entry>,
    /// 插入顺序即 LRU 顺序（队首最旧）。
    order: VecDeque<String>,
    total_bytes: usize,
    capacity: usize,
    max_entry_bytes: usize,
    max_total_bytes: usize,
    ttl: Duration,
}

impl Inner {
    fn remove(&mut self, key: &str) -> Option<Entry> {
        let entry = self.entries.remove(key)?;
        self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
        self.order.retain(|existing| existing != key);
        Some(entry)
    }

    fn touch(&mut self, key: &str) {
        self.order.retain(|existing| existing != key);
        self.order.push_back(key.to_string());
    }
}

/// 有界、并发安全、可显式失效的工具目录缓存。
pub struct ToolCatalogCache {
    inner: Mutex<Inner>,
    clock: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl std::fmt::Debug for ToolCatalogCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolCatalogCache").finish_non_exhaustive()
    }
}

impl Default for ToolCatalogCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolCatalogCache {
    /// 以默认上限构造（容量 32、单条 2 MiB、总 16 MiB、TTL 30 分钟）。
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(
            DEFAULT_CAPACITY,
            DEFAULT_MAX_ENTRY_BYTES,
            DEFAULT_MAX_TOTAL_BYTES,
            DEFAULT_TTL,
        )
    }

    /// 以显式上限构造（用于测试与资源约束场景）。
    #[must_use]
    pub fn with_limits(
        capacity: usize,
        max_entry_bytes: usize,
        max_total_bytes: usize,
        ttl: Duration,
    ) -> Self {
        Self::with_clock(
            capacity,
            max_entry_bytes,
            max_total_bytes,
            ttl,
            Instant::now,
        )
    }

    /// 以可注入时钟构造（TTL 判定用；测试无需真实等待）。
    #[must_use]
    pub fn with_clock<F>(
        capacity: usize,
        max_entry_bytes: usize,
        max_total_bytes: usize,
        ttl: Duration,
        clock: F,
    ) -> Self
    where
        F: Fn() -> Instant + Send + Sync + 'static,
    {
        Self {
            inner: Mutex::new(Inner {
                entries: HashMap::new(),
                order: VecDeque::new(),
                total_bytes: 0,
                capacity: capacity.max(1),
                max_entry_bytes,
                max_total_bytes,
                ttl,
            }),
            clock: Box::new(clock),
        }
    }

    /// 读取命中（过期视为 miss 并移除；命中刷新 LRU 顺序但不延长 TTL）。
    #[must_use]
    pub fn get(&self, key: &str) -> Option<Vec<McpTool>> {
        self.get_set(key).map(|set| set.tools)
    }

    /// 读取完整工具集（含截断标记）；过期视为 miss 并移除。
    #[must_use]
    pub fn get_set(&self, key: &str) -> Option<McpToolSet> {
        let now = (self.clock)();
        let mut inner = self.inner.lock().ok()?;
        if inner
            .entries
            .get(key)
            .is_some_and(|entry| now.saturating_duration_since(entry.published_at) > inner.ttl)
        {
            inner.remove(key);
            return None;
        }
        let entry = inner.entries.get(key)?;
        let set = McpToolSet {
            tools: entry.tools.clone(),
            truncated: entry.truncated,
        };
        inner.touch(key);
        Some(set)
    }

    /// 写入一条目录。条目字节超限或超总量上限时**拒绝写入**（返回 `false`），
    /// 不静默截断；写入后按 LRU 淘汰到容量与总字节上限之内。
    pub fn put(&self, key: &str, tools: Vec<McpTool>) -> bool {
        self.put_set(
            key,
            McpToolSet {
                tools,
                truncated: false,
            },
        )
    }

    /// 写入完整工具集（保留截断标记）。
    pub fn put_set(&self, key: &str, set: McpToolSet) -> bool {
        let bytes = estimate_bytes(&set.tools);
        let now = (self.clock)();
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        if bytes > inner.max_entry_bytes || bytes > inner.max_total_bytes {
            // 单条过大：移除旧值，不保留半份。
            inner.remove(key);
            return false;
        }
        inner.remove(key);
        inner.entries.insert(
            key.to_string(),
            Entry {
                tools: set.tools,
                truncated: set.truncated,
                bytes,
                published_at: now,
            },
        );
        inner.order.push_back(key.to_string());
        inner.total_bytes = inner.total_bytes.saturating_add(bytes);
        while inner.entries.len() > inner.capacity || inner.total_bytes > inner.max_total_bytes {
            let Some(oldest) = inner.order.pop_front() else {
                break;
            };
            if let Some(entry) = inner.entries.remove(&oldest) {
                inner.total_bytes = inner.total_bytes.saturating_sub(entry.bytes);
            }
        }
        true
    }

    /// 显式失效单条（配置变更、会话失效、`list_changed` 通知）；返回是否命中移除。
    pub fn invalidate(&self, key: &str) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        inner.remove(key).is_some()
    }

    /// 清空全部条目。
    pub fn clear(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.entries.clear();
            inner.order.clear();
            inner.total_bytes = 0;
        }
    }

    /// 当前条目数。
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner
            .lock()
            .map(|inner| inner.entries.len())
            .unwrap_or(0)
    }

    /// 是否为空。
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 当前累计字节（诊断用）。
    #[must_use]
    pub fn total_bytes(&self) -> usize {
        self.inner
            .lock()
            .map(|inner| inner.total_bytes)
            .unwrap_or(0)
    }
}

/// 估算一组工具的字节量（名称＋描述＋schema 序列化；有界近似，用于上限判定）。
fn estimate_bytes(tools: &[McpTool]) -> usize {
    tools
        .iter()
        .map(|tool| {
            tool.name.len() + tool.description.len() + tool.input_schema.to_string().len() + 16
        })
        .sum()
}

/// 目录缓存键：服务器名＋连接目标＋参数＋协议版本 的 SHA-256。
///
/// 配置内容变化（命令/URL/参数）或协商版本变化即产生不同键，旧键自然失效；
/// 调用方也可显式 [`ToolCatalogCache::invalidate`]。
#[must_use]
pub fn cache_key(server: &McpServerConfig, protocol_version: &str) -> String {
    let mut canonical = String::new();
    canonical.push_str(&server.name);
    canonical.push('\u{1f}');
    canonical.push_str(&server.command);
    canonical.push('\u{1f}');
    canonical.push_str(server.url.as_deref().unwrap_or(""));
    canonical.push('\u{1f}');
    canonical.push_str(&server.args.join("\u{1e}"));
    canonical.push('\u{1f}');
    for (key, value) in &server.env {
        canonical.push_str(key);
        canonical.push('\u{1d}');
        canonical.push_str(value);
        canonical.push('\u{1e}');
    }
    canonical.push('\u{1f}');
    if let Some(oauth) = &server.oauth {
        canonical.push_str(&oauth.key_parts().join("\u{1d}"));
    }
    canonical.push('\u{1f}');
    canonical.push_str(protocol_version);
    whcode_domain::hash::Sha256Hex::digest_hex(canonical.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn tool(name: &str, desc: &str) -> McpTool {
        McpTool {
            name: name.to_string(),
            description: desc.to_string(),
            input_schema: json!({"type": "object"}),
        }
    }

    #[test]
    fn hit_and_miss() {
        let cache = ToolCatalogCache::new();
        assert!(cache.get("s").is_none(), "空缓存 miss");
        assert!(cache.put("s", vec![tool("a", "x")]));
        let hit = cache.get("s").expect("命中");
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].name, "a");
    }

    #[test]
    fn capacity_evicts_oldest_lru() {
        let cache = ToolCatalogCache::with_limits(
            2,
            DEFAULT_MAX_ENTRY_BYTES,
            DEFAULT_MAX_TOTAL_BYTES,
            DEFAULT_TTL,
        );
        assert!(cache.put("a", vec![tool("a", "1")]));
        assert!(cache.put("b", vec![tool("b", "2")]));
        // 访问 a，使 b 成为最旧。
        assert!(cache.get("a").is_some());
        assert!(cache.put("c", vec![tool("c", "3")]));
        assert_eq!(cache.len(), 2, "容量封顶 2");
        assert!(cache.get("b").is_none(), "最旧条目被淘汰");
        assert!(cache.get("a").is_some() && cache.get("c").is_some());
    }

    #[test]
    fn ttl_expiry_is_explicit() {
        let base = Instant::now();
        let offset = Arc::new(AtomicU64::new(0));
        let clock_offset = Arc::clone(&offset);
        let cache = ToolCatalogCache::with_clock(
            8,
            DEFAULT_MAX_ENTRY_BYTES,
            DEFAULT_MAX_TOTAL_BYTES,
            Duration::from_secs(60),
            move || base + Duration::from_millis(clock_offset.load(Ordering::SeqCst)),
        );
        assert!(cache.put("s", vec![tool("a", "x")]));
        assert!(cache.get("s").is_some(), "TTL 内命中");
        offset.store(61_000, Ordering::SeqCst);
        assert!(cache.get("s").is_none(), "超过 TTL 必须失效");
        assert_eq!(cache.len(), 0, "过期条目已移除");
    }

    #[test]
    fn oversized_entry_is_rejected() {
        let cache = ToolCatalogCache::with_limits(8, 64, DEFAULT_MAX_TOTAL_BYTES, DEFAULT_TTL);
        let big = tool("big", &"d".repeat(200));
        assert!(!cache.put("s", vec![big]), "单条超上限必须拒绝写入");
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.total_bytes(), 0);
    }

    #[test]
    fn total_bytes_bound_evicts() {
        // 单条约 100 字节；总量上限 250 → 至多容纳 2 条。
        let cache = ToolCatalogCache::with_limits(64, 200, 250, DEFAULT_TTL);
        for index in 0..6 {
            assert!(cache.put(&format!("s{index}"), vec![tool("t", &"d".repeat(60))]));
        }
        assert!(
            cache.total_bytes() <= 250,
            "总量不得超过上限：{}",
            cache.total_bytes()
        );
        assert!(cache.len() <= 2, "应淘汰到总量上限内：{}", cache.len());
    }

    #[test]
    fn invalidate_and_clear() {
        let cache = ToolCatalogCache::new();
        assert!(cache.put("a", vec![tool("a", "x")]));
        assert!(cache.put("b", vec![tool("b", "y")]));
        assert!(cache.invalidate("a"), "命中移除");
        assert!(!cache.invalidate("a"), "重复失效为 false");
        assert!(cache.get("a").is_none());
        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn concurrent_access_is_safe_and_bounded() {
        let cache = Arc::new(ToolCatalogCache::with_limits(
            4,
            DEFAULT_MAX_ENTRY_BYTES,
            DEFAULT_MAX_TOTAL_BYTES,
            DEFAULT_TTL,
        ));
        let mut handles = Vec::new();
        for thread in 0..8 {
            let cache = Arc::clone(&cache);
            handles.push(std::thread::spawn(move || {
                for index in 0..50 {
                    let key = format!("k{}", (thread + index) % 6);
                    let _ = cache.put(&key, vec![tool("t", "d")]);
                    {
                        let _value = cache.get(&key);
                    }
                    if index % 7 == 0 {
                        cache.invalidate(&key);
                    }
                }
            }));
        }
        for handle in handles {
            handle.join().expect("线程不 panic");
        }
        assert!(cache.len() <= 4, "并发下容量仍封顶：{}", cache.len());
    }

    #[test]
    fn cache_key_changes_with_config_and_version() {
        let base = McpServerConfig {
            name: "s".to_string(),
            command: "cmd".to_string(),
            url: None,
            args: vec!["a".to_string()],
            env: std::collections::BTreeMap::new(),
            timeout_ms: 1000,
            max_output_bytes: 1024,
            enabled: true,
            oauth: None,
        };
        let key1 = cache_key(&base, "2025-06-18");
        let key2 = cache_key(&base, "2025-06-18");
        assert_eq!(key1, key2, "同配置同版本键稳定");
        assert_ne!(key1, cache_key(&base, "2024-11-05"), "版本变化换键");

        let mut changed = base.clone();
        changed.args = vec!["b".to_string()];
        assert_ne!(key1, cache_key(&changed, "2025-06-18"), "参数变化换键");
    }
}
