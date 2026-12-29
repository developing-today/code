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
fn restore_ignores_arrived_key_but_restore_held_for_good_holds_it() {
    let mut pool = WaitingPool::<u32, &'static str>::new(WaitingLimits::new(4, 10_000));
    let _ = pool.arrived(10, 100);

    pool.restore(author(1), 10, [], "ignored", 100).unwrap();
    assert!(!pool.contains(&10));

    pool.restore_held_for_good(author(1), 10, "fork-proof", 100)
        .unwrap();
    assert!(pool.contains(&10));
    assert_eq!(pool.expire(10_100), vec![(author(1), "fork-proof")]);
}
