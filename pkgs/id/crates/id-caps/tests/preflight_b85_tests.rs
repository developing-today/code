#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::preflight::{DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight};

#[test]
fn matching_declared_scanned_and_offered_sides_pass_preflight() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        components: BTreeSet::from(["ui.text".to_owned()]),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        components: BTreeSet::from(["ui.text".to_owned()]),
    };
    let report = preflight(&declared, &scanned, &offered);
    assert!(report.passes());
    assert!(report.disagreements.is_empty());
}

#[test]
fn uncertified_scan_and_missing_offer_produce_blocking_disagreements() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        components: BTreeSet::new(),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["time.now".to_owned(), "net.out".to_owned()]),
        certified: false,
    };
    let offered = OfferedSide::default();
    let report = preflight(&declared, &scanned, &offered);
    assert!(!report.passes());
    assert!(
        report
            .blocking()
            .any(|d| d.kind == DisagreementKind::ScanUncertified)
    );
    assert!(
        report
            .blocking()
            .any(|d| d.kind == DisagreementKind::ScannedExceedsDeclared)
    );
    assert!(
        report
            .blocking()
            .any(|d| d.kind == DisagreementKind::NotOffered)
    );
}

#[test]
fn declared_not_scanned_is_non_blocking_warning() {
    assert!(!DisagreementKind::DeclaredNotScanned.is_blocking());
    assert!(DisagreementKind::NotOffered.is_blocking());
    assert!(DisagreementKind::ComponentNotOffered.is_blocking());
}
