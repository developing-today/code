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
fn arrived_releases_waiters_in_arrival_order_and_unblocks_chain() {
    let mut pool = WaitingPool::<u32, u32>::new(WaitingLimits::new(10, 10_000));
    pool.insert(author(1), 2, [1], 20, 100).unwrap();
    pool.insert(author(2), 3, [1], 30, 101).unwrap();
    pool.insert(author(1), 4, [2], 40, 102).unwrap();
    assert_eq!(pool.len(), 3);

    let r1 = pool.arrived(1, 110);
    assert_eq!(r1, vec![20, 30]);
    assert_eq!(pool.len(), 1);

    let r2 = pool.arrived(2, 111);
    assert_eq!(r2, vec![40]);
    assert!(pool.is_empty());
}
