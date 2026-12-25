#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_shorthand::{ShorthandError, ShorthandPolicy};

#[test]
fn usize_max_default_slot_fails_with_expansion_too_large() {
    let policy = ShorthandPolicy::new(usize::MAX);
    let err = policy.expand("x").unwrap_err();
    assert_eq!(err, ShorthandError::ExpansionTooLarge);
    assert_eq!(err.class(), "expansion_too_large");
}

#[test]
fn huge_unallocatable_default_slot_fails_with_expansion_too_large() {
    let policy = ShorthandPolicy::new(usize::MAX / 2);
    let err = policy.expand("x").unwrap_err();
    assert_eq!(err, ShorthandError::ExpansionTooLarge);
}
