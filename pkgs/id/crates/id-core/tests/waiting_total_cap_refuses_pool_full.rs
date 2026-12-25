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
fn total_cap_bounds_distinct_authors_with_pool_full() {
    let mut pool = WaitingPool::<u32, u32>::new(WaitingLimits::new(5, 10_000).with_total(3));
    pool.insert(author(1), 1, [99], 1, 100).unwrap();
    pool.insert(author(2), 2, [99], 2, 101).unwrap();
    pool.insert(author(3), 3, [99], 3, 102).unwrap();

    assert_eq!(
        pool.insert(author(4), 4, [99], 4, 103),
        Err(WaitRefusal::PoolFull)
    );
    assert_eq!(pool.len(), 3);
}
