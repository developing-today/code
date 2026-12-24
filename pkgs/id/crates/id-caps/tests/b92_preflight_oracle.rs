#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::preflight::{DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight};

#[test]
fn preflight_passes_when_declared_scanned_and_offered_align() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        components: BTreeSet::from(["core".to_owned()]),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        components: BTreeSet::from(["core".to_owned()]),
    };
    let report = preflight(&declared, &scanned, &offered);
    assert!(report.passes());
    assert_eq!(report.blocking().count(), 0);
}

#[test]
fn preflight_blocks_when_scanned_exceeds_declared_or_not_offered() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        components: BTreeSet::new(),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        components: BTreeSet::new(),
    };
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

#[test]
fn over_declaration_is_non_blocking_warning_only() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["time.now".to_owned(), "kv.read".to_owned()]),
        components: BTreeSet::new(),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["time.now".to_owned(), "kv.read".to_owned()]),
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
}
