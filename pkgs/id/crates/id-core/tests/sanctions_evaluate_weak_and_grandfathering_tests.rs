//! ABI boundary note: this host-side Rust integration test exercises
//! `id_core::sanctions::evaluate` (`SanctionsBoundary`, `ListVersion`, `DecisionOutcome`)
//! strictly above the Plaza guest ABI v1 boundary (`pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`); it declares no FFI exports or Roc shims.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{ListSource, ListVersion, SanctionsBoundary, SanctionsEntry};
use std::collections::BTreeSet;

fn sample_list(version: u64, effective_from: u64, entries: Vec<SanctionsEntry>) -> ListVersion {
    ListVersion {
        id: "op-list-b41".to_owned(),
        version,
        source: ListSource::OperatorSupplied {
            derivation: "operator test fixture".to_owned(),
        },
        effective_from,
        effective_to: None,
        entries,
        signature: "sig".to_owned(),
    }
}

fn sample_boundary() -> SanctionsBoundary {
    SanctionsBoundary::new(
        "op-list-b41".to_owned(),
        BTreeSet::from([EnforcementPoint::AccountCreation, EnforcementPoint::Login]),
        "contact compliance@example.org".to_owned(),
    )
    .unwrap()
}
use id_core::sanctions::{DecisionOutcome, evaluate};

#[test]
fn weak_match_and_existing_access_flag_for_review_while_new_strong_denies() {
    let boundary = sample_boundary();
    let list = sample_list(
        2,
        100,
        vec![SanctionsEntry::Person {
            native_id: "P-100".into(),
            names: BTreeSet::from(["Sam Rivera".into()]),
            date_of_birth: None,
        }],
    );

    // Weak name-only match never denies.
    let weak = evaluate(
        &boundary,
        &list,
        EnforcementPoint::AccountCreation,
        None,
        &BTreeSet::new(),
        &BTreeSet::from(["Sam Rivera".into()]),
        false,
        200,
    )
    .unwrap();
    assert_eq!(weak.outcome, DecisionOutcome::FlagForReview);
    assert_eq!(weak.matched_entry.as_deref(), Some("P-100"));
    assert_eq!(
        weak.appeal_path.as_deref(),
        Some("contact compliance@example.org")
    );

    // Strong match with existing access -> FlagForReview (grandfathering).
    let grandfathered = evaluate(
        &boundary,
        &list,
        EnforcementPoint::Login,
        None,
        &BTreeSet::from(["P-100".into()]),
        &BTreeSet::new(),
        true,
        200,
    )
    .unwrap();
    assert_eq!(grandfathered.outcome, DecisionOutcome::FlagForReview);

    // Strong match with no existing access -> Deny with appeal path.
    let denied = evaluate(
        &boundary,
        &list,
        EnforcementPoint::AccountCreation,
        None,
        &BTreeSet::from(["P-100".into()]),
        &BTreeSet::new(),
        false,
        200,
    )
    .unwrap();
    assert_eq!(denied.outcome, DecisionOutcome::Deny);
    assert_eq!(denied.matched_entry.as_deref(), Some("P-100"));
    assert_eq!(
        denied.appeal_path.as_deref(),
        Some("contact compliance@example.org")
    );
}
