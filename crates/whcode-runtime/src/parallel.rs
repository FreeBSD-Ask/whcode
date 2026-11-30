//! 有界并行执行器（FR-826／ADR-106）。
//!
//! 只做一件事：把一批**相互独立**的任务交给固定数量的作用域线程执行，结果按输入
//! 索引排序。线程数由调用方的 [`ConcurrencyGate`] 上限与任务数共同钳制；执行器不
//! 创建常驻线程、不持有全局状态、不实现超时（超时归各任务自身）。
//!
//! 设计档案：`docs/analysis/concurrency-executor-2026-11-30.md`。

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use crate::worker::ConcurrencyGate;

/// 实际 worker 数：空输入为 0；否则不超过任务数与门限上限，至少 1。
#[must_use]
pub fn effective_workers(items: usize, limit: usize) -> usize {
    if items == 0 {
        0
    } else {
        items.min(limit.max(1))
    }
}

/// 有界并行执行一批任务，返回 `(输入索引, 结果)`，按索引升序。
///
/// - 任务数 0：返回空，不取许可、不建线程；
/// - 任务数 1 或门限为 1：在调用线程内执行，仍取一次许可；
/// - 其余：最多 `min(门限, 任务数)` 个作用域线程，作用域退出时全部 join。
///
/// 单任务 panic 会经作用域传播；Mutex 中毒按“继续取数据”处理，不把中毒当成功信号。
pub fn run_bounded<T, R, F>(items: Vec<T>, gate: &ConcurrencyGate, task: F) -> Vec<(usize, R)>
where
    T: Send,
    R: Send,
    F: Fn(T) -> R + Sync,
{
    let workers = effective_workers(items.len(), gate.limit());
    if workers == 0 {
        return Vec::new();
    }
    if workers == 1 {
        return items
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let _permit = gate.acquire();
                (index, task(item))
            })
            .collect();
    }
    let capacity = items.len();
    let queue = Mutex::new(
        items
            .into_iter()
            .enumerate()
            .collect::<VecDeque<(usize, T)>>(),
    );
    let results = Mutex::new(Vec::with_capacity(capacity));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let next = queue
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .pop_front();
                    let Some((index, item)) = next else {
                        break;
                    };
                    let _permit = gate.acquire();
                    let value = task(item);
                    results
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push((index, value));
                }
            });
        }
    });
    let mut output = results.into_inner().unwrap_or_else(PoisonError::into_inner);
    output.sort_by_key(|(index, _)| *index);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn empty_input_returns_empty_without_acquiring() {
        let gate = ConcurrencyGate::new(4);
        let output = run_bounded(Vec::<u8>::new(), &gate, |value| value);
        assert!(output.is_empty());
        assert_eq!(gate.active(), 0, "空批次不得取许可");
    }

    #[test]
    fn single_task_runs_on_calling_thread() {
        let gate = ConcurrencyGate::new(4);
        let caller = std::thread::current().id();
        let output = run_bounded(vec![7_u8], &gate, move |value| {
            assert_eq!(std::thread::current().id(), caller, "单任务不得另起线程");
            value * 2
        });
        assert_eq!(output, vec![(0, 14)]);
        assert_eq!(gate.active(), 0, "许可必须归还");
    }

    #[test]
    fn parallelism_is_bounded_and_observed() {
        let gate = ConcurrencyGate::new(3);
        let active = AtomicUsize::new(0);
        let max_active = AtomicUsize::new(0);
        let items: Vec<usize> = (0..9).collect();
        let output = run_bounded(items, &gate, |value| {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            max_active.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            active.fetch_sub(1, Ordering::SeqCst);
            value * 2
        });
        assert!(
            max_active.load(Ordering::SeqCst) <= 3,
            "在途任务数不得超过门限"
        );
        assert!(
            max_active.load(Ordering::SeqCst) >= 2,
            "多任务批次必须实际发生并行"
        );
        assert_eq!(output.len(), 9);
        for (index, value) in output {
            assert_eq!(value, index * 2, "结果按输入索引排序");
        }
        assert_eq!(gate.active(), 0, "批次结束许可全部归还");
    }

    #[test]
    fn results_are_sorted_by_input_index_even_when_completion_differs() {
        let gate = ConcurrencyGate::new(4);
        let output = run_bounded(vec![30_u64, 10, 20, 0], &gate, |value| {
            std::thread::sleep(Duration::from_millis(value));
            value
        });
        let indices: Vec<usize> = output.iter().map(|(index, _)| *index).collect();
        assert_eq!(indices, vec![0, 1, 2, 3], "完成顺序不得影响输出顺序");
    }

    #[test]
    fn effective_workers_is_clamped() {
        assert_eq!(effective_workers(0, 4), 0);
        assert_eq!(effective_workers(1, 4), 1);
        assert_eq!(effective_workers(10, 4), 4);
        assert_eq!(effective_workers(10, 0), 1, "门限 0 按 1 处理");
        assert_eq!(effective_workers(2, 100), 2);
    }
}
