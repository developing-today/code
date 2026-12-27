//! Rejection reason oracle: Eq, Copy, and `HashSet` behavior.
//!
//! Refs #10192

use std::collections::HashSet;

use id_core::rejection::Reason;

#[test]
fn rejection_reasons_are_distinct_copy_and_hashable() {
    let all = [Reason::Voided, Reason::Waiting, Reason::Frozen];
    let mut set = HashSet::new();
    for r in all {
        set.insert(r);
        set.insert(r);
    }
    assert_eq!(set.len(), 3);
    assert_ne!(Reason::Voided, Reason::Waiting);
    assert_ne!(Reason::Waiting, Reason::Frozen);
    assert_ne!(Reason::Voided, Reason::Frozen);
}
