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
fn dep_free_inserts_bypass_hold_and_preserve_order_in_take_ready() {
    let mut pool =
        WaitingPool::<u32, &'static str>::new(WaitingLimits::new(0, 1_000).with_total(0));
    pool.insert(author(1), 1, [], "first", 10).unwrap();
    pool.insert(author(1), 2, [], "second", 11).unwrap();
    pool.insert(author(1), 1, [], "dup-in-ready", 12).unwrap();

    assert!(pool.is_empty());
    assert_eq!(pool.take_ready(), vec!["first", "second"]);
    assert_eq!(pool.take_ready(), [] as [&str; 0]);
}
