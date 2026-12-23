#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::rejection::Reason;
use std::collections::HashSet;

#[test]
fn rejection_reasons_have_distinct_variants_and_non_empty_display() {
    let all = [Reason::Voided, Reason::Waiting, Reason::Frozen];
    let set: HashSet<Reason> = all.into_iter().collect();
    assert_eq!(set.len(), 3);

    let labels: HashSet<String> = all.iter().map(ToString::to_string).collect();
    assert_eq!(labels.len(), 3);
    assert!(labels.iter().all(|s| !s.is_empty()));
}
