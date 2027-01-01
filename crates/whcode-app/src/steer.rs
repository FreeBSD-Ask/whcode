//! 会话级中途投喂队列注册表（z.A.002／FR-808，ADR-100）。
//!
//! [`crate::turn::SteerHandle`] 是单个 turn 的有界投喂队列，但调用方要能在
//! **turn 运行期间**往队列里塞一条（前端在生成中再次提交输入），就必须有一个不依赖
//! turn 线程栈的共享入口。本模块提供这个入口：进程内的 `session_id → SteerHandle` 映射。
//!
//! 生命周期与 `active_turns` 槽位同源：turn 派发时 `SteerRegistry::register` 建立并登记，
//! turn 结束 `SteerRegistry::clear` 清理；队列随 handle 最后一次引用释放而消失，
//! **不跨 turn 保留**（与 ADR-100 的口径一致）。活跃 turn 受
//! `MAX_ACTIVE_TURNS` 上界，因此登记条目天然有界，无需额外容量限制。
//!
//! 只保存 `Arc`，不触库、不落盘、不进事件：投喂队列是运行态内存，不是事实记录。
//! steer 端点按会话取用 `SteerRegistry::handle`；取不到即“该会话无活跃 turn”，
//! 由调用方映射为“非队列可投喂状态”，不得伪造成功。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::turn::SteerHandle;

/// 进程内的会话级投喂队列注册表。
#[derive(Debug, Default)]
pub struct SteerRegistry {
    inner: Mutex<HashMap<String, SteerHandle>>,
}

impl SteerRegistry {
    /// 新建空注册表。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// turn 开始：为会话登记一个新的投喂队列并返回同一队列的 handle。
    ///
    /// 同会话重复登记会**覆盖**旧队列：单会话单活跃 turn（`TurnMarker` 拒绝并发），
    /// 因此正常路径不会出现覆盖；出现即上一个 turn 未清理，其残留队列作废是正确的
    /// 失败方向（不会把旧 turn 的投喂喂给新 turn）。
    pub fn register(&self, session_id: impl Into<String>) -> SteerHandle {
        let handle = SteerHandle::new();
        match self.inner.lock() {
            Ok(mut map) => {
                map.insert(session_id.into(), handle.clone());
            }
            Err(err) => {
                // 锁中毒是内部一致性破坏：登记失败会让 steer 端点取不到队列
                // （前端按“无活跃 turn”处理），比静默放行更安全。这里无法把错误
                // 返回给 turn 派发方而不改其签名，故按降级处理并显式告警。
                whcode_domain::diagnostics::emit(
                    "app",
                    &format!("steer 注册表锁中毒（本次 turn 无投喂队列）：{err}"),
                );
            }
        }
        handle
    }

    /// steer 端点用：取会话当前活跃 turn 的队列；无活跃 turn 返回 `None`。
    pub fn handle(&self, session_id: &str) -> Option<SteerHandle> {
        self.inner
            .lock()
            .ok()
            .and_then(|map| map.get(session_id).cloned())
    }

    /// turn 结束：清理会话队列（幂等，可重复调用）。
    pub fn clear(&self, session_id: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(session_id);
        }
    }
}

/// 进程内共享句柄（serve 装配根注入到路由与 worker 各一份）。
pub type SharedSteerRegistry = Arc<SteerRegistry>;

/// 新建共享注册表。
#[must_use]
pub fn shared() -> SharedSteerRegistry {
    Arc::new(SteerRegistry::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 登记后能取到同一队列：注册方与 steer 端点看到的是同一个底层队列。
    #[test]
    fn register_then_send_reaches_the_same_queue() {
        let registry = SteerRegistry::new();
        let handle = registry.register("S-1");
        let from_registry = registry.handle("S-1").expect("登记后必须可取");

        handle.send("纠偏一条").expect("投喂成功");
        // 从注册表取到的 handle 必须指向同一队列（不同队列会看到长度为 0）。
        assert_eq!(from_registry.len(), 1, "端点与注册方必须看到同一队列");
    }

    /// 未登记会话返回 None：无活跃 turn，端点据此拒绝投喂，不伪造成功。
    #[test]
    fn unknown_session_has_no_queue() {
        let registry = SteerRegistry::new();
        assert!(registry.handle("S-none").is_none());
    }

    /// turn 结束清理后队列消失：不跨 turn 保留投喂。
    #[test]
    fn clear_removes_the_queue() {
        let registry = SteerRegistry::new();
        {
            let _value = registry.register("S-2");
        }
        registry.clear("S-2");
        assert!(registry.handle("S-2").is_none(), "清理后不得再可取");
        // 幂等：重复清理是 no-op，不 panic。
        registry.clear("S-2");
    }

    /// 重复登记覆盖旧队列：上一个 turn 的投喂不会漏给新 turn。
    #[test]
    fn re_register_overwrites_the_previous_queue() {
        let registry = SteerRegistry::new();
        let first = registry.register("S-3");
        first.send("旧 turn 的投喂").expect("投喂成功");

        let second = registry.register("S-3");
        // 新队列是空的：旧投喂随覆盖作废。
        assert!(second.is_empty(), "新队列必须为空");
        assert!(
            registry.handle("S-3").expect("可取").is_empty(),
            "注册表里必须是新队列"
        );
    }
}
