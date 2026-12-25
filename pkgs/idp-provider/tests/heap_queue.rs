//! Tests for the BinaryHeap scheduler-queue contract (issue
//! #24976): `peek_mut` in-place priority adjustment vs `pop` +
//! `push`, and `Reverse<T>` min-heap ordering property tests on
//! signed boundary values. Oracle: the `std::collections::
//! BinaryHeap` documented semantics (max-heap by `Ord`,
//! `peek_mut` guard restores the invariant on drop, `Reverse`
//! inverts the ordering). Randomised cases use a fixed-seed
//! splitmix64 generator so they are deterministic property
//! tests, not samples.

use idp_provider::heap_queue::*;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    /// Priorities biased to include the signed boundaries and
    /// their neighbours, where subtraction comparators overflow.
    fn priority(&mut self) -> i64 {
        match self.next() % 8 {
            0 => i64::MIN,
            1 => i64::MAX,
            2 => i64::MIN + 1,
            3 => i64::MAX - 1,
            4 => 0,
            5 => -1,
            _ => (self.next() % 2001) as i64 - 1000,
        }
    }
}

#[test]
fn reverse_drain_is_sorted_on_boundary_values() {
    let values = [
        i64::MAX,
        i64::MIN,
        0,
        -1,
        1,
        i64::MIN + 1,
        i64::MAX - 1,
        i64::MIN,
        i64::MAX,
    ];
    assert_eq!(
        reverse_min_heap_drain(&values),
        vec![
            i64::MIN,
            i64::MIN,
            i64::MIN + 1,
            -1,
            0,
            1,
            i64::MAX - 1,
            i64::MAX,
            i64::MAX
        ]
    );
    assert_eq!(reverse_min_heap_drain(&[]), Vec::<i64>::new());
}

#[test]
fn reverse_min_heap_ordering_property() {
    // Property: for every generated multiset, the Reverse drain
    // is exactly the sorted multiset (non-decreasing, same
    // elements). Oracle: Vec::sort.
    let mut rng = Rng(0x24976);
    for case in 0..200 {
        let len = (rng.next() % 65) as usize;
        let values: Vec<i64> = (0..len).map(|_| rng.priority()).collect();
        let drained = reverse_min_heap_drain(&values);
        let mut sorted = values.clone();
        sorted.sort();
        assert_eq!(drained, sorted, "case {case}: {values:?}");
        assert!(drained.windows(2).all(|w| w[0] <= w[1]));
    }
}

#[test]
fn queue_service_order_is_priority_then_fifo() {
    let mut queue = SchedulerQueue::new();
    queue.push(5, 50);
    queue.push(1, 10);
    queue.push(5, 51);
    queue.push(1, 11);
    queue.push(-3, 99);
    let order: Vec<u64> = queue.drain_sorted().iter().map(|t| t.payload).collect();
    assert_eq!(order, vec![99, 10, 11, 50, 51]);
}

#[test]
fn peek_mut_adjustment_reseats_the_head() {
    let mut queue = SchedulerQueue::new();
    queue.push(1, 10);
    queue.push(2, 20);
    queue.push(3, 30);
    // Demote the head below the others: it must be served last.
    assert!(queue.adjust_top_peek_mut(9));
    let order: Vec<u64> = queue.drain_sorted().iter().map(|t| t.payload).collect();
    assert_eq!(order, vec![20, 30, 10]);
    // Empty queue: adjustment is a no-op returning false.
    let mut empty = SchedulerQueue::new();
    assert!(!empty.adjust_top_peek_mut(0));
    assert!(!empty.adjust_top_pop_push(0));
}

#[test]
fn peek_mut_matches_pop_push_property() {
    // Property: over generated workloads, adjusting the head via
    // peek_mut yields exactly the pop+push service order, and
    // the multiset of served payloads is the pushed multiset.
    let mut rng = Rng(0xB1A2);
    for case in 0..200 {
        let n = 1 + (rng.next() % 40) as usize;
        let tasks: Vec<(i64, u64)> = (0..n).map(|i| (rng.priority(), i as u64)).collect();
        let adjustments: Vec<i64> = (0..n).map(|_| rng.priority()).collect();
        let (via_peek_mut, via_pop_push) = adjustment_service_orders(&tasks, &adjustments);
        assert_eq!(via_peek_mut, via_pop_push, "case {case}");
        let mut served = via_peek_mut.clone();
        served.sort();
        assert_eq!(served, (0..n as u64).collect::<Vec<_>>(), "case {case}");
    }
}

#[test]
fn boundary_priorities_never_overflow() {
    // i64::MIN head promoted/demoted across the full range: the
    // comparison-based ordering must stay total and panic-free.
    let mut queue = SchedulerQueue::new();
    queue.push(i64::MIN, 1);
    queue.push(i64::MAX, 2);
    assert_eq!(queue.peek().unwrap().payload, 1);
    assert!(queue.adjust_top_peek_mut(i64::MAX));
    // Both at MAX now: FIFO by seq serves payload 1 first.
    assert_eq!(queue.pop().unwrap().payload, 1);
    assert_eq!(queue.pop().unwrap().payload, 2);
    assert!(queue.is_empty());
}
