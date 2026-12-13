//! BinaryHeap scheduler-queue contract (issue #24976).
//!
//! Oracles: std `BinaryHeap` is a max-heap — `peek`/`pop` yield
//! the greatest element. `PeekMut` mutates the greatest element
//! in place and, on drop, sifts it to its new position if its
//! order changed: an in-place priority adjustment therefore costs
//! one sift and never changes the queue length. The equivalent
//! `pop` + `push` adjustment costs two heap operations and dips
//! the length by one between them — observable to any concurrent
//! length check, and the slot churn a hot scheduler queue avoids
//! by using `peek_mut`. This module makes the comparison
//! executable with a deterministic cost model (heap operations
//! and length dips counted, not wall-clock time).
//!
//! `Reverse<T>` inverts ordering, turning the max-heap into a
//! min-heap; the property tests in the crate's test path assert
//! the drained order is fully sorted ascending, including on
//! signed boundary values (`i64::MIN`, `-1`, `0`, `1`,
//! `i64::MAX`) where a broken inversion would surface first.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// One scheduler job. Ordering is by `priority` (higher first);
/// ties break FIFO by `seq` (lower sequence first), so the heap
/// order is total and deterministic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Job {
    pub priority: i64,
    pub seq: u64,
    pub payload: u32,
}

impl Ord for Job {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.priority
            .cmp(&other.priority)
            // In a max-heap the "greatest" pops first; a lower seq
            // must compare greater so it pops before later arrivals
            // of equal priority.
            .then_with(|| other.seq.cmp(&self.seq))
            .then_with(|| self.payload.cmp(&other.payload))
    }
}

impl PartialOrd for Job {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Cumulative operation counters for one scheduler queue.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct QueueStats {
    /// In-place `peek_mut` adjustments performed.
    pub peekmut_adjustments: u64,
    /// `pop` + `push` adjustments performed.
    pub poppush_adjustments: u64,
    /// Times the queue length dipped during an adjustment
    /// (only the pop+push path can dip).
    pub length_dips: u64,
}

/// A scheduler priority queue over `BinaryHeap<Job>`.
#[derive(Clone, Debug, Default)]
pub struct SchedulerQueue {
    heap: BinaryHeap<Job>,
    stats: QueueStats,
}

impl SchedulerQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, job: Job) {
        self.heap.push(job);
    }

    pub fn pop(&mut self) -> Option<Job> {
        self.heap.pop()
    }

    pub fn peek(&self) -> Option<&Job> {
        self.heap.peek()
    }

    pub fn len(&self) -> usize {
        self.heap.len()
    }

    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    pub fn stats(&self) -> QueueStats {
        self.stats
    }

    /// Adjust the top job's priority in place via `PeekMut`:
    /// one sift on drop, length never changes. Returns false on
    /// an empty queue.
    pub fn adjust_top_peekmut(&mut self, new_priority: i64) -> bool {
        match self.heap.peek_mut() {
            Some(mut top) => {
                top.priority = new_priority;
                self.stats.peekmut_adjustments += 1;
                true
            }
            None => false,
        }
    }

    /// Adjust the top job's priority via `pop` + `push`: the
    /// reference equivalent of [`Self::adjust_top_peekmut`], with
    /// the length dip recorded. Returns false on an empty queue.
    pub fn adjust_top_poppush(&mut self, new_priority: i64) -> bool {
        match self.heap.pop() {
            Some(mut job) => {
                self.stats.length_dips += 1;
                job.priority = new_priority;
                self.heap.push(job);
                self.stats.poppush_adjustments += 1;
                true
            }
            None => false,
        }
    }

    /// Drain the queue in pop order (highest priority first,
    /// FIFO on ties).
    pub fn drain_in_order(&mut self) -> Vec<Job> {
        let mut out = Vec::with_capacity(self.heap.len());
        while let Some(j) = self.heap.pop() {
            out.push(j);
        }
        out
    }
}

/// Drain `values` through a `BinaryHeap<Reverse<i64>>` min-heap,
/// yielding them in ascending order.
pub fn drain_min_first(values: &[i64]) -> Vec<i64> {
    let mut heap: BinaryHeap<Reverse<i64>> =
        values.iter().map(|&v| Reverse(v)).collect();
    let mut out = Vec::with_capacity(heap.len());
    while let Some(Reverse(v)) = heap.pop() {
        out.push(v);
    }
    out
}

/// Outcome of the deterministic adjustment comparison.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BenchOutcome {
    pub jobs: usize,
    pub adjustments: usize,
    /// Heap operations used by the peek_mut path (one per
    /// adjustment).
    pub peekmut_ops: u64,
    pub peekmut_length_dips: u64,
    /// Heap operations used by the pop+push path (two per
    /// adjustment).
    pub poppush_ops: u64,
    pub poppush_length_dips: u64,
    /// Both paths leave the queue in the identical pop order.
    pub final_orders_equal: bool,
}

/// Deterministic benchmark: build a queue of 64 jobs with
/// pseudo-random priorities (fixed-seed LCG, no external input),
/// then apply the same scripted sequence of top-priority
/// adjustments through each path on a freshly built queue and
/// compare operation counts and final pop order.
pub fn benchmark_adjustments(adjustments: &[i64]) -> BenchOutcome {
    fn build() -> SchedulerQueue {
        let mut q = SchedulerQueue::new();
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        for seq in 0..64u64 {
            // LCG (Knuth MMIX constants): deterministic priorities
            // in [-1000, 1000].
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let priority = ((state >> 33) % 2001) as i64 - 1000;
            q.push(Job {
                priority,
                seq,
                payload: seq as u32,
            });
        }
        q
    }

    let mut a = build();
    for &p in adjustments {
        a.adjust_top_peekmut(p);
    }
    let a_stats = a.stats();
    let a_order = a.drain_in_order();

    let mut b = build();
    for &p in adjustments {
        b.adjust_top_poppush(p);
    }
    let b_stats = b.stats();
    let b_order = b.drain_in_order();

    BenchOutcome {
        jobs: 64,
        adjustments: adjustments.len(),
        peekmut_ops: a_stats.peekmut_adjustments,
        peekmut_length_dips: a_stats.length_dips,
        poppush_ops: b_stats.poppush_adjustments * 2,
        poppush_length_dips: b_stats.length_dips,
        final_orders_equal: a_order == b_order,
    }
}
