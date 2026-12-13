//! BinaryHeap scheduler-queue tests (issue #24976).
//! Oracles: std `BinaryHeap` max-heap order, `PeekMut` drop sifts
//! the mutated top element, `Reverse<T>` inverts ordering (a
//! drained min-heap is a sorted-ascending oracle), and a sorted
//! `Vec` model for the seeded property run.

use idp_provider::binary_heap_queue::{
    benchmark_adjustments, drain_min_first, Job, SchedulerQueue,
};

fn job(priority: i64, seq: u64) -> Job {
    Job {
        priority,
        seq,
        payload: seq as u32,
    }
}

fn queue_of(priorities: &[i64]) -> SchedulerQueue {
    let mut q = SchedulerQueue::new();
    for (i, &p) in priorities.iter().enumerate() {
        q.push(job(p, i as u64));
    }
    q
}

#[test]
fn pop_order_is_priority_desc_fifo_on_ties() {
    let mut q = queue_of(&[5, 9, 9, 1, 9, 5]);
    let order: Vec<(i64, u64)> = q
        .drain_in_order()
        .iter()
        .map(|j| (j.priority, j.seq))
        .collect();
    assert_eq!(
        order,
        vec![(9, 1), (9, 2), (9, 4), (5, 0), (5, 5), (1, 3)]
    );
}

#[test]
fn peekmut_raise_keeps_top_and_length() {
    let mut q = queue_of(&[5, 9, 3]);
    assert_eq!(q.peek().unwrap().priority, 9);
    assert!(q.adjust_top_peekmut(42));
    assert_eq!(q.len(), 3);
    assert_eq!(q.peek().unwrap().priority, 42);
    assert_eq!(q.stats().peekmut_adjustments, 1);
    assert_eq!(q.stats().length_dips, 0);
}

#[test]
fn peekmut_lower_sifts_top_down() {
    let mut q = queue_of(&[5, 9, 3]);
    assert!(q.adjust_top_peekmut(-7));
    // The demoted job sifted below both remaining jobs.
    assert_eq!(q.peek().unwrap().priority, 5);
    let order: Vec<i64> = q.drain_in_order().iter().map(|j| j.priority).collect();
    assert_eq!(order, vec![5, 3, -7]);
}

#[test]
fn peekmut_unchanged_priority_leaves_order() {
    let mut q = queue_of(&[5, 9, 3]);
    let top = q.peek().unwrap().priority;
    assert!(q.adjust_top_peekmut(top));
    let order: Vec<i64> = q.drain_in_order().iter().map(|j| j.priority).collect();
    assert_eq!(order, vec![9, 5, 3]);
}

#[test]
fn adjustments_on_empty_queue_are_noops() {
    let mut q = SchedulerQueue::new();
    assert!(!q.adjust_top_peekmut(10));
    assert!(!q.adjust_top_poppush(10));
    assert!(q.is_empty());
    assert_eq!(q.stats().length_dips, 0);
}

#[test]
fn benchmark_peekmut_matches_poppush_at_half_the_ops() {
    let script = [100, -50, 7, 999, 0, -1000, 55];
    let out = benchmark_adjustments(&script);
    assert!(out.final_orders_equal);
    assert_eq!(out.jobs, 64);
    assert_eq!(out.adjustments, script.len());
    assert_eq!(out.peekmut_ops, script.len() as u64);
    assert_eq!(out.peekmut_length_dips, 0);
    assert_eq!(out.poppush_ops, 2 * script.len() as u64);
    assert_eq!(out.poppush_length_dips, script.len() as u64);
}

#[test]
fn reverse_drain_sorts_signed_boundary_values() {
    let values = [
        i64::MAX,
        0,
        i64::MIN,
        1,
        -1,
        i64::MAX,
        i64::MIN + 1,
        -1,
        0,
    ];
    assert_eq!(
        drain_min_first(&values),
        vec![
            i64::MIN,
            i64::MIN + 1,
            -1,
            -1,
            0,
            0,
            1,
            i64::MAX,
            i64::MAX
        ]
    );
}

#[test]
fn reverse_drain_matches_sorted_model_on_seeded_values() {
    // Property run: 500 deterministic pseudo-random i64s spanning
    // the full signed range; the min-heap drain must equal the
    // sorted Vec oracle exactly, duplicates included.
    let mut state: u64 = 0xD1B5_4A32_D192_ED03;
    let mut values: Vec<i64> = Vec::new();
    for _ in 0..500 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        values.push((state >> 11) as i64 - (1i64 << 52));
    }
    // Force the extremes into the sample as well.
    values.push(i64::MIN);
    values.push(i64::MAX);
    let mut oracle = values.clone();
    oracle.sort_unstable();
    assert_eq!(drain_min_first(&values), oracle);
}

#[test]
fn reverse_of_reverse_restores_max_heap_order() {
    let values = [3, -2, 7, 7, 0, -100, 42];
    let mut max_first: Vec<i64> = {
        let mut heap: std::collections::BinaryHeap<i64> = values.iter().copied().collect();
        let mut out = Vec::new();
        while let Some(v) = heap.pop() {
            out.push(v);
        }
        out
    };
    let mut min_first = drain_min_first(&values);
    min_first.reverse();
    assert_eq!(max_first, min_first);
    max_first.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(min_first, max_first);
}
