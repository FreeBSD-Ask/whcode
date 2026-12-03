//! # 全局有界执行器（T455／FR-826／ADR-106）
//!
//! 进程级两个固定闸门：**CPU 批**（上限 `min(可用并行度, 8)`）与 **I/O 批**（上限 4）。
//! 闸门只约束在途任务数，不创建线程；线程仍由 [`crate::parallel::run_bounded`] 按批次
//! 作用域创建并在批次结束回收。
//!
//! 全仓共用同一对静态实例：各面若各自 `ConcurrencyGate::new(4)`，聚合并发会随面数放大；
//! 统一入口后，“全局有界”可由 [`limits`] 与闸门 `active()` 观测。
//!
//! 口径来源：ADR-106（CPU `min(核, 8)`、I/O 显式上限）、NFR-211（每会话无新增常驻线程）。

use std::sync::OnceLock;

use crate::worker::ConcurrencyGate;

/// CPU 批上限的硬顶（ADR-106：`min(可用核数, 8)`）。
pub const CPU_LIMIT_CAP: usize = 8;

/// I/O 批上限（MCP 握手、文件索引等阻塞面共用）。
pub const IO_LIMIT: usize = 4;

struct Gates {
    cpu: ConcurrencyGate,
    io: ConcurrencyGate,
}

static GATES: OnceLock<Gates> = OnceLock::new();

fn gates() -> &'static Gates {
    GATES.get_or_init(|| Gates {
        cpu: ConcurrencyGate::new(cpu_limit()),
        io: ConcurrencyGate::new(IO_LIMIT),
    })
}

/// CPU 批上限：可用并行度钳到 `1..=CPU_LIMIT_CAP`。
///
/// 探测口径与 `whcode_platform::available_physical_cores` 一致（可用并行度，非严格
/// 物理核数）；结论中不得把它当作物理核数。
#[must_use]
pub fn cpu_limit() -> usize {
    usize::try_from(whcode_platform::available_physical_cores())
        .unwrap_or(1)
        .clamp(1, CPU_LIMIT_CAP)
}

/// 全局 CPU 闸门（惰性初始化，进程内唯一）。
#[must_use]
pub fn cpu_gate() -> &'static ConcurrencyGate {
    &gates().cpu
}

/// 全局 I/O 闸门（惰性初始化，进程内唯一）。
#[must_use]
pub fn io_gate() -> &'static ConcurrencyGate {
    &gates().io
}

/// 执行器上限快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecutorLimits {
    /// CPU 批上限。
    pub cpu: usize,
    /// I/O 批上限。
    pub io: usize,
}

/// 当前进程的执行器上限（读自真实闸门，不重新计算）。
#[must_use]
pub fn limits() -> ExecutorLimits {
    ExecutorLimits {
        cpu: cpu_gate().limit(),
        io: io_gate().limit(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_bounded_and_stable() {
        let snapshot = limits();
        assert!(
            (1..=CPU_LIMIT_CAP).contains(&snapshot.cpu),
            "CPU 上限必须在 1..={CPU_LIMIT_CAP}，实际 {}",
            snapshot.cpu
        );
        assert_eq!(snapshot.io, IO_LIMIT);
        assert_eq!(snapshot.cpu, cpu_gate().limit());
        assert_eq!(snapshot.io, io_gate().limit());
        assert_eq!(snapshot, limits(), "同一进程内上限不得漂移");
    }

    #[test]
    fn gates_are_process_wide_singletons() {
        assert!(std::ptr::eq(cpu_gate(), cpu_gate()), "CPU 闸门必须唯一");
        assert!(std::ptr::eq(io_gate(), io_gate()), "I/O 闸门必须唯一");
        assert!(
            !std::ptr::eq(cpu_gate(), io_gate()),
            "CPU 与 I/O 必须是独立闸门"
        );
    }

    #[test]
    fn permits_are_bounded_and_released() {
        let gate = io_gate();
        let before = gate.active();
        let permits: Vec<_> = (0..gate.limit()).map(|_| gate.acquire()).collect();
        assert_eq!(gate.active(), before + gate.limit());
        drop(permits);
        assert_eq!(gate.active(), before, "许可 Drop 必须归还");
    }
}
