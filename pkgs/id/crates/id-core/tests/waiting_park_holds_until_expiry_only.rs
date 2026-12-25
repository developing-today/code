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
fn parked_events_are_never_released_by_arrivals_and_only_drop_on_expiry() {
    let mut pool = WaitingPool::<u32, &'static str>::new(WaitingLimits::new(4, 1_000));
    pool.park(author(1), 7, "parked", 500).unwrap();
    assert!(pool.contains(&7));
    assert_eq!(pool.take_ready(), [] as [&str; 0]);

    assert_eq!(pool.arrived(1, 600), [] as [&str; 0]);
    assert!(pool.contains(&7));

    assert_eq!(pool.expire(1_500), vec![(author(1), "parked")]);
    assert!(!pool.contains(&7));
}
