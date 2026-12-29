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
fn handed_out_duplicate_guard_blocks_reinsert_until_forget() {
    let mut pool = WaitingPool::<u32, &'static str>::new(WaitingLimits::new(4, 10_000));
    pool.insert(author(1), 5, [], "first", 100).unwrap();
    assert_eq!(pool.take_ready(), vec!["first"]);

    pool.insert(author(1), 5, [], "dup-while-in-flight", 101)
        .unwrap();
    assert_eq!(pool.take_ready(), [] as [&str; 0]);

    pool.forget(&5);
    pool.insert(author(1), 5, [], "after-forget", 102).unwrap();
    assert_eq!(pool.take_ready(), vec!["after-forget"]);
}
