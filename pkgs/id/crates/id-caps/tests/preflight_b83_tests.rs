#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::preflight::{DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight};

#[test]
fn aligned_certified_three_sides_pass_preflight() {
    let caps = BTreeSet::from(["chat.post".to_owned()]);
    let comps = BTreeSet::from(["list".to_owned()]);
    let declared = DeclaredSide {
        capabilities: caps.clone(),
        components: comps.clone(),
    };
    let scanned = ScannedSide {
        capabilities: caps.clone(),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: caps,
        components: comps,
    };

    let report = preflight(&declared, &scanned, &offered);
    assert!(report.passes());
    assert!(report.disagreements.is_empty());
}

#[test]
fn uncertified_scan_and_scanned_exceeds_declared_are_blocking() {
    let declared = DeclaredSide::default();
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["http.fetch".to_owned()]),
        certified: false,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["http.fetch".to_owned()]),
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
fn missing_offered_component_blocks_preflight() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::new(),
        components: BTreeSet::from(["canvas-3d".to_owned()]),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::new(),
        certified: true,
    };
    let offered = OfferedSide::default();

    let report = preflight(&declared, &scanned, &offered);
    assert!(!report.passes());
    assert!(
        report
            .blocking()
            .any(|d| d.kind == DisagreementKind::ComponentNotOffered && d.is_component)
    );
}
