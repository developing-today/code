#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::waiting::{
    AuthorKey, DEFAULT_MAX_AGE_MS, DEFAULT_PER_AUTHOR, DEFAULT_TOTAL, WaitRefusal, WaitingLimits,
    WaitingPool,
};

const fn author(id: u8) -> AuthorKey {
    [id; 32]
}

#[test]
fn held_by_returns_author_events_in_arrival_order_including_parked() {
    let mut pool = WaitingPool::<u32, &'static str>::new(WaitingLimits::new(10, 10_000));
    pool.insert(author(1), 1, [99], "a1-first", 100).unwrap();
    pool.insert(author(2), 2, [99], "a2-only", 101).unwrap();
    pool.park(author(1), 3, "a1-parked", 102).unwrap();
    pool.insert(author(1), 4, [99], "a1-third", 103).unwrap();

    let a1_events: Vec<&str> = pool.held_by(&author(1)).copied().collect();
    assert_eq!(a1_events, vec!["a1-first", "a1-parked", "a1-third"]);
    let a2_events: Vec<&str> = pool.held_by(&author(2)).copied().collect();
    assert_eq!(a2_events, vec!["a2-only"]);
    assert!(pool.contains(&1));
    assert!(pool.contains(&3));
    assert!(!pool.contains(&99));
}
