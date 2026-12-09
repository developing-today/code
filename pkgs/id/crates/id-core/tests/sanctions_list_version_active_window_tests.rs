#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::collections::BTreeSet;
use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{ListSource, ListVersion, SanctionsBoundary, SanctionsEntry};

fn sample_list(version: u64, effective_from: u64, entries: Vec<SanctionsEntry>) -> ListVersion {
    ListVersion {
        id: "op-list-b41".to_string(),
        version,
        source: ListSource::OperatorSupplied {
            derivation: "operator test fixture".to_string(),
        },
        effective_from,
        effective_to: None,
        entries,
        signature: "sig".to_string(),
    }
}

fn sample_boundary() -> SanctionsBoundary {
    SanctionsBoundary::new(
        "op-list-b41".to_string(),
        BTreeSet::from([EnforcementPoint::AccountCreation, EnforcementPoint::Login]),
        "contact compliance@example.org".to_string(),
    )
    .unwrap()
}
#[test]
fn list_version_active_window_is_half_open() {
    let mut lv = sample_list(1, 1000, vec![]);
    assert!(!lv.is_active_at(999));
    assert!(lv.is_active_at(1000));
    assert!(lv.is_active_at(u64::MAX));

    lv.effective_to = Some(2000);
    assert!(!lv.is_active_at(999));
    assert!(lv.is_active_at(1000));
    assert!(lv.is_active_at(1999));
    assert!(!lv.is_active_at(2000));
    assert!(!lv.is_active_at(2001));
}
