//! # 子进程树终止与有界回收（FR-409）
//!
//! 平台终止原语在 `whcode-platform`（`terminate_tree`／`child_pids`）；本模块提供
//! 上层统一语义，供 worker、LSP 客户端等所有子进程持有者复用，避免各自手写
//! “kill 直接子进程”的弱版本：
//!
//! - 先按进程树终止，失败退回单进程 kill；
//! - 结果如实返回：失败时调用方必须把“树可能残留”写入对外结果，不得声称已回收；
//! - 回收有界：终止失败时 `wait()` 可能无限阻塞，按宽限期轮询后返回。

use std::process::Child;
use std::time::{Duration, Instant};

/// 轮询间隔。
const POLL: Duration = Duration::from_millis(10);

/// 回收宽限：超过即放弃等待（进程可能仍在内核中残留，由调用方上报）。
pub const REAP_GRACE: Duration = Duration::from_secs(2);

/// 终止子进程树并回收；返回 `Err` 表示进程树终止失败（孙进程可能残留）。
pub fn terminate_tree_and_reap(child: &mut Child) -> Result<(), String> {
    let tree = whcode_platform::process::terminate_tree(child.id());
    if tree.is_err() {
        let _kill = child.kill();
    }
    reap_bounded(child);
    tree.map_err(|err| format!("{err}"))
}

/// 有界回收：避免 `wait()` 在终止失败后无限阻塞。
pub fn reap_bounded(child: &mut Child) {
    let deadline = Instant::now() + REAP_GRACE;
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) if Instant::now() >= deadline => return,
            Ok(None) => std::thread::sleep(POLL),
        }
    }
}
