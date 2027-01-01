//! # 同步原语：互斥锁中毒的统一处理
//!
//! Rust 的 `Mutex` 在持有线程 panic 后进入中毒状态，`lock()` 返回 `Err`。
//! 全仓统一策略：**恢复内部值并继续**（`PoisonError::into_inner`），而不是让
//! 一次 panic 级联成此后所有请求的 panic（2026-12-20 安全审计）。
//!
//! 依据：中毒只表示“曾有线程在持锁时 panic”，不代表数据必然损坏；恢复后由
//! 具体模块的不变式与测试继续把关。需要 fail-fast 的场景必须显式 `match`，
//! 不得依赖 `expect` 的默认行为。

use std::sync::{Mutex, MutexGuard, PoisonError};

/// 互斥锁扩展：中毒时恢复内部值。
pub trait MutexExt<T> {
    /// 加锁；持有线程曾 panic 时恢复并继续。
    fn lock_or_recover(&self) -> MutexGuard<'_, T>;
}

impl<T> MutexExt<T> for Mutex<T> {
    fn lock_or_recover(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// 中毒后仍可取锁：恢复语义的唯一出处。
    #[test]
    fn poisoned_lock_is_recovered() {
        let mutex = Arc::new(Mutex::new(7_u32));
        let poisoned = Arc::clone(&mutex);
        let _joined = std::thread::spawn(move || {
            let _guard = poisoned.lock().expect("首次加锁");
            panic!("测试：持锁 panic");
        })
        .join();
        assert!(mutex.lock().is_err(), "先确认确实中毒");
        assert_eq!(*mutex.lock_or_recover(), 7, "恢复后读到原值");
    }
}
