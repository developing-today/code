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
fn release_unblocks_waiters_without_growing_arrived_set() {
    let mut pool = WaitingPool::<u32, &'static str>::new(WaitingLimits::new(4, 10_000));
    pool.insert(author(1), 2, [1], "child", 100).unwrap();
    assert_eq!(pool.release(1, 101), vec!["child"]);

    pool.insert(author(1), 3, [1], "later-waiter", 102).unwrap();
    assert!(pool.contains(&3));
    assert_eq!(pool.take_ready(), [] as [&str; 0]);
}
