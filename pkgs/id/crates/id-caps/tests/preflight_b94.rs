#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::preflight::{
    DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight,
};

#[test]
fn matching_certified_sides_pass_preflight_cleanly() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["clock.now".to_owned()]),
        components: BTreeSet::from(["layout".to_owned()]),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["clock.now".to_owned()]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["clock.now".to_owned()]),
        components: BTreeSet::from(["layout".to_owned()]),
    };
    let report = preflight(&declared, &scanned, &offered);
    assert!(report.passes());
    assert!(report.disagreements.is_empty());
}

#[test]
fn uncertified_scan_and_undeclared_usage_block_preflight() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::new(),
        components: BTreeSet::new(),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["clock.now".to_owned()]),
        certified: false,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["clock.now".to_owned()]),
        components: BTreeSet::new(),
    };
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
}

#[test]
fn missing_offered_component_blocks_while_declared_not_scanned_is_recorded() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["clock.now".to_owned()]),
        components: BTreeSet::from(["missing-comp".to_owned()]),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::new(),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["clock.now".to_owned()]),
        components: BTreeSet::new(),
    };
    let report = preflight(&declared, &scanned, &offered);
    assert!(!report.passes());
    assert!(
        report
            .disagreements
            .iter()
            .any(|d| d.kind == DisagreementKind::ComponentNotOffered && d.kind.is_blocking())
    );
    assert!(
        report
            .disagreements
            .iter()
            .any(|d| d.kind == DisagreementKind::DeclaredNotScanned)
    );
}
