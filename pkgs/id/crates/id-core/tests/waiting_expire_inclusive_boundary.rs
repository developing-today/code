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
fn expire_drops_events_at_exact_max_age_and_returns_once() {
    let mut pool = WaitingPool::<u32, &'static str>::new(WaitingLimits::new(10, 500));
    pool.insert(author(1), 1, [99], "early", 1_000).unwrap();
    pool.insert(author(2), 2, [99], "later", 1_200).unwrap();

    assert_eq!(pool.expire(1_499), [] as [([u8; 32], &str); 0]);
    assert_eq!(pool.len(), 2);

    assert_eq!(pool.expire(1_500), vec![(author(1), "early")]);
    assert_eq!(pool.expire(1_500), [] as [([u8; 32], &str); 0]);
    assert_eq!(pool.len(), 1);

    assert_eq!(pool.expire(1_700), vec![(author(2), "later")]);
    assert!(pool.is_empty());
}
