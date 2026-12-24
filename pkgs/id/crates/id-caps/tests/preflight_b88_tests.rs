#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::preflight::{DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight};

#[test]
fn aligned_certified_sides_pass_with_zero_disagreements() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        components: BTreeSet::from(["gateway".to_owned()]),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        components: BTreeSet::from(["gateway".to_owned()]),
    };

    let report = preflight(&declared, &scanned, &offered);
    assert!(report.passes());
    assert!(report.disagreements.is_empty());
    assert_eq!(report.blocking().count(), 0);
}

#[test]
fn over_declaration_is_reported_but_non_blocking() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["time.now".to_owned(), "records.read".to_owned()]),
        components: BTreeSet::new(),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["time.now".to_owned(), "records.read".to_owned()]),
        components: BTreeSet::new(),
    };

    let report = preflight(&declared, &scanned, &offered);
    assert!(report.passes());
    assert!(
        report
            .disagreements
            .iter()
            .any(|d| d.kind == DisagreementKind::DeclaredNotScanned)
    );
    assert!(!DisagreementKind::DeclaredNotScanned.is_blocking());
}

#[test]
fn uncertified_scan_and_missing_component_block_preflight() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::new(),
        components: BTreeSet::from(["gpu".to_owned()]),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::new(),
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
            .any(|d| d.kind == DisagreementKind::ComponentNotOffered && d.is_component)
    );
}

#[test]
fn scanned_exceeds_declared_and_not_offered_are_blocking() {
    let declared = DeclaredSide::default();
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["secret.cap".to_owned()]),
        certified: true,
    };
    let offered = OfferedSide::default();

    let report = preflight(&declared, &scanned, &offered);
    assert!(!report.passes());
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
