//! BinaryHeap scheduler-queue contract (issue #24976). Oracles:
//! the `std::collections::BinaryHeap` documentation — a max-heap
//! by `Ord`, `peek_mut` returns a guard whose drop restores the
//! heap invariant after the top element is mutated in place, and
//! wrapping values in `Reverse` turns the max-heap into a
//! min-heap; the scheduler consequence is that adjusting the
//! head task's priority via `peek_mut` is observably equivalent
//! to `pop` + `push` of the adjusted task, at O(log n) for the
//! sift instead of the same cost paid through two public
//! operations and an intermediate state where the queue does not
//! contain the task at all.
//!
//! This module is the executable form of those rules for the
//! provider's scheduler-shaped queues: tasks ordered by
//! `(priority, sequence)` ascending, the in-place adjustment, the
//! pop+push adjustment kept as the reference implementation the
//! property tests check equivalence against, and the `Reverse`
//! min-heap drain the ordering property tests pin — including on
//! signed boundary values (`i64::MIN`/`MAX` and neighbours), where
//! a subtraction-based comparator would overflow and a
//! comparison-based one cannot.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// One schedulable task. Ordering is by `(priority, seq)`:
/// lower priority value runs first; ties break by insertion
/// sequence (FIFO within a priority), never by payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeapTask {
    pub priority: i64,
    pub seq: u64,
    pub payload: u64,
}

impl Ord for HeapTask {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Comparison only — never subtraction — so boundary
        // priorities (i64::MIN vs i64::MAX) cannot overflow.
        (self.priority, self.seq).cmp(&(other.priority, other.seq))
    }
}

impl PartialOrd for HeapTask {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// A min-first scheduler queue over `BinaryHeap<Reverse<_>>`.
#[derive(Clone, Debug, Default)]
pub struct SchedulerQueue {
    heap: BinaryHeap<Reverse<HeapTask>>,
    next_seq: u64,
}

impl SchedulerQueue {
    pub fn new() -> Self {
        SchedulerQueue::default()
    }

    pub fn len(&self) -> usize {
        self.heap.len()
    }

    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    /// Enqueue a task at `priority`; returns its sequence number.
    pub fn push(&mut self, priority: i64, payload: u64) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.heap.push(Reverse(HeapTask {
            priority,
            seq,
            payload,
        }));
        seq
    }

    /// The head task (lowest priority, then lowest seq), if any.
    pub fn peek(&self) -> Option<&HeapTask> {
        self.heap.peek().map(|r| &r.0)
    }

    /// Remove and return the head task.
    pub fn pop(&mut self) -> Option<HeapTask> {
        self.heap.pop().map(|r| r.0)
    }

    /// Adjust the head task's priority IN PLACE via `peek_mut`:
    /// mutating through the guard and dropping it restores the
    /// heap invariant, so the task is re-seated without ever
    /// leaving the queue. Returns false on an empty queue.
    pub fn adjust_top_peek_mut(&mut self, new_priority: i64) -> bool {
        match self.heap.peek_mut() {
            Some(mut top) => {
                top.0.priority = new_priority;
                true
            }
            None => false,
        }
    }

    /// The reference adjustment: pop the head, change its
    /// priority, push it back. Kept so the property tests can
    /// prove `adjust_top_peek_mut` observably equivalent.
    pub fn adjust_top_pop_push(&mut self, new_priority: i64) -> bool {
        match self.heap.pop() {
            Some(Reverse(mut task)) => {
                task.priority = new_priority;
                self.heap.push(Reverse(task));
                true
            }
            None => false,
        }
    }

    /// Drain the queue in service order.
    pub fn drain_sorted(mut self) -> Vec<HeapTask> {
        let mut out = Vec::with_capacity(self.heap.len());
        while let Some(task) = self.pop() {
            out.push(task);
        }
        out
    }
}

/// Drain `values` through a `BinaryHeap<Reverse<i64>>`: the
/// min-heap drain, non-decreasing by construction. Exposed for
/// the `Reverse<T>` ordering property tests.
pub fn reverse_min_heap_drain(values: &[i64]) -> Vec<i64> {
    let mut heap: BinaryHeap<Reverse<i64>> = values.iter().copied().map(Reverse).collect();
    let mut out = Vec::with_capacity(values.len());
    while let Some(Reverse(v)) = heap.pop() {
        out.push(v);
    }
    out
}

/// Benchmark-shaped comparison used by the crate's benchmark
/// test: run the same workload (push all, then repeatedly adjust
/// the head and pop it) through both adjustment strategies and
/// return both service orders. The property the benchmark rests
/// on — and the tests assert — is that the two orders are equal.
pub fn adjustment_service_orders(
    tasks: &[(i64, u64)],
    adjustments: &[i64],
) -> (Vec<u64>, Vec<u64>) {
    let run = |use_peek_mut: bool| -> Vec<u64> {
        let mut queue = SchedulerQueue::new();
        for &(priority, payload) in tasks {
            queue.push(priority, payload);
        }
        let mut order = Vec::new();
        for &new_priority in adjustments {
            if queue.is_empty() {
                break;
            }
            if use_peek_mut {
                queue.adjust_top_peek_mut(new_priority);
            } else {
                queue.adjust_top_pop_push(new_priority);
            }
            if let Some(task) = queue.pop() {
                order.push(task.payload);
            }
        }
        while let Some(task) = queue.pop() {
            order.push(task.payload);
        }
        order
    };
    (run(true), run(false))
}
