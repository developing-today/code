#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::rejection::Reason;

#[test]
fn all_rejection_reasons_have_distinct_non_empty_display_strings() {
    let reasons = [Reason::Voided, Reason::Waiting, Reason::Frozen];
    let rendered: BTreeSet<String> = reasons.iter().map(ToString::to_string).collect();
    assert_eq!(rendered.len(), 3);
    assert!(rendered.iter().all(|s| !s.is_empty()));
    assert_ne!(Reason::Voided, Reason::Waiting);
    assert_ne!(Reason::Waiting, Reason::Frozen);
}
