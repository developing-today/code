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
fn waiting_limits_defaults_and_is_due_boundary_checks() {
    let def = WaitingLimits::default();
    assert_eq!(def.per_author(), DEFAULT_PER_AUTHOR);
    assert_eq!(def.total(), DEFAULT_TOTAL);
    assert_eq!(def.max_age_ms(), DEFAULT_MAX_AGE_MS);

    let custom = WaitingLimits::new(4, 1_000).with_total(10);
    assert_eq!(custom.per_author(), 4);
    assert_eq!(custom.total(), 10);
    assert_eq!(custom.max_age_ms(), 1_000);

    assert!(!custom.is_due(5_000, 4_999));
    assert!(!custom.is_due(5_000, 5_999));
    assert!(custom.is_due(5_000, 6_000));
    assert!(custom.is_due(5_000, 9_000));
}
