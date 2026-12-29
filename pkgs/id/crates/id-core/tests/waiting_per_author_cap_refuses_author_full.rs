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
fn per_author_cap_refuses_excess_without_blocking_other_authors() {
    let mut pool = WaitingPool::<u32, u32>::new(WaitingLimits::new(2, 10_000).with_total(10));
    pool.insert(author(1), 1, [99], 1, 100).unwrap();
    pool.insert(author(1), 2, [99], 2, 101).unwrap();
    assert_eq!(pool.waiting_count(author(1)), 2);

    assert_eq!(
        pool.insert(author(1), 3, [99], 3, 102),
        Err(WaitRefusal::AuthorFull)
    );
    pool.insert(author(2), 4, [99], 4, 103).unwrap();
    assert_eq!(pool.waiting_count(author(2)), 1);
    assert_eq!(pool.len(), 3);
}
