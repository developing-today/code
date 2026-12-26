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
fn event_with_multiple_deps_waits_until_final_dep_arrives() {
    let mut pool = WaitingPool::<u32, &'static str>::new(WaitingLimits::new(10, 10_000));
    pool.insert(author(1), 10, [1, 2, 3], "join", 100).unwrap();

    assert_eq!(pool.arrived(1, 101), [] as [&str; 0]);
    assert!(pool.contains(&10));
    assert_eq!(pool.arrived(2, 102), [] as [&str; 0]);
    assert!(pool.contains(&10));
    assert_eq!(pool.arrived(3, 103), vec!["join"]);
    assert!(!pool.contains(&10));
}
