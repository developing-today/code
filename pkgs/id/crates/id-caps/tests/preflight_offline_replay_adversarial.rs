//! Defensive offline-replay and adversarial boundary tests for
//! [`id_caps::preflight`].
//!
//! Covers fail-closed uncertified scans, undeclared/unoffered capability
//! blocking, non-blocking over-declaration vs blocking component gaps,
//! compound exfiltration disclosures, and deterministic replay purity
//! across input orderings (Refs #18877, Refs #21498).

use std::collections::BTreeSet;

use id_caps::preflight::{
    CompoundDisclosure, DeclaredSide, Disagreement, DisagreementKind, OfferedSide, ScannedSide,
    Side, preflight,
};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn uncertified_scan_fails_closed_even_when_all_capabilities_and_components_match() {
    let declared = DeclaredSide {
        capabilities: set(&["fs.scoped", "clock.wall"]),
        components: set(&["ui.canvas"]),
    };
    let scanned = ScannedSide {
        capabilities: set(&["fs.scoped", "clock.wall"]),
        certified: false,
    };
    let offered = OfferedSide {
        capabilities: set(&["fs.scoped", "clock.wall"]),
        components: set(&["ui.canvas"]),
    };

    let report = preflight(&declared, &scanned, &offered);
    assert!(!report.passes());
    assert!(DisagreementKind::ScanUncertified.is_blocking());
    let blocking: Vec<&Disagreement> = report.blocking().collect();
    assert_eq!(
        blocking,
        vec![&Disagreement {
            subject: String::new(),
            is_component: false,
            kind: DisagreementKind::ScanUncertified,
            present_on: None,
        }]
    );
}

#[test]
fn undeclared_scanned_capability_and_missing_offer_block_deterministically() {
    let declared = DeclaredSide {
        capabilities: set(&["clock.wall"]),
        components: BTreeSet::new(),
    };
    let scanned = ScannedSide {
        capabilities: set(&["clock.wall", "fs.scoped", "net.socket"]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: set(&["clock.wall", "fs.scoped"]),
        components: BTreeSet::new(),
    };

    let report = preflight(&declared, &scanned, &offered);
    assert!(!report.passes());

    // fs.scoped is scanned+offered but not declared -> ScannedExceedsDeclared.
    assert!(report.disagreements.contains(&Disagreement {
        subject: "fs.scoped".to_owned(),
        is_component: false,
        kind: DisagreementKind::ScannedExceedsDeclared,
        present_on: None,
    }));

    // net.socket is scanned but neither declared nor offered -> both ScannedExceedsDeclared and NotOffered(Scanned).
    assert!(report.disagreements.contains(&Disagreement {
        subject: "net.socket".to_owned(),
        is_component: false,
        kind: DisagreementKind::ScannedExceedsDeclared,
        present_on: None,
    }));
    assert!(report.disagreements.contains(&Disagreement {
        subject: "net.socket".to_owned(),
        is_component: false,
        kind: DisagreementKind::NotOffered,
        present_on: Some(Side::Scanned),
    }));
    assert_eq!(report.blocking().count(), 3);
}

#[test]
fn declared_not_scanned_is_non_blocking_while_unoffered_declared_or_component_blocks() {
    // 1. Over-declared capability that IS offered does not block execution.
    let declared_ok = DeclaredSide {
        capabilities: set(&["clock.wall", "fs.scoped"]),
        components: set(&["ui.canvas"]),
    };
    let scanned_ok = ScannedSide {
        capabilities: set(&["clock.wall"]),
        certified: true,
    };
    let offered_ok = OfferedSide {
        capabilities: set(&["clock.wall", "fs.scoped"]),
        components: set(&["ui.canvas"]),
    };
    let ok_report = preflight(&declared_ok, &scanned_ok, &offered_ok);
    assert!(ok_report.passes());
    assert!(!DisagreementKind::DeclaredNotScanned.is_blocking());
    assert_eq!(ok_report.blocking().count(), 0);
    assert_eq!(
        ok_report.disagreements,
        vec![Disagreement {
            subject: "fs.scoped".to_owned(),
            is_component: false,
            kind: DisagreementKind::DeclaredNotScanned,
            present_on: None,
        }]
    );

    // 2. Over-declared capability NOT offered emits both DeclaredNotScanned and blocking NotOffered(Declared).
    let offered_narrow = OfferedSide {
        capabilities: set(&["clock.wall"]),
        components: BTreeSet::new(),
    };
    let blocked_report = preflight(&declared_ok, &scanned_ok, &offered_narrow);
    assert!(!blocked_report.passes());
    assert!(blocked_report.disagreements.contains(&Disagreement {
        subject: "fs.scoped".to_owned(),
        is_component: false,
        kind: DisagreementKind::NotOffered,
        present_on: Some(Side::Declared),
    }));
    assert!(blocked_report.disagreements.contains(&Disagreement {
        subject: "ui.canvas".to_owned(),
        is_component: true,
        kind: DisagreementKind::ComponentNotOffered,
        present_on: None,
    }));
    assert_eq!(blocked_report.blocking().count(), 2);
}

#[test]
fn compound_exfiltration_disclosure_fires_only_when_both_caps_are_offered_and_prospective() {
    // One cap declared, the other scanned, both offered -> prospective union triggers disclosure.
    let declared = DeclaredSide {
        capabilities: set(&["fs.scoped"]),
        components: BTreeSet::new(),
    };
    let scanned = ScannedSide {
        capabilities: set(&["http.fetch"]),
        certified: true,
    };
    let offered_both = OfferedSide {
        capabilities: set(&["fs.scoped", "http.fetch"]),
        components: BTreeSet::new(),
    };
    let report_both = preflight(&declared, &scanned, &offered_both);
    assert_eq!(
        report_both.disclosures,
        vec![CompoundDisclosure::ScopedFsPlusHttp]
    );
    assert_eq!(
        CompoundDisclosure::ScopedFsPlusHttp.code(),
        "compound.exfiltration.scoped_fs_plus_http"
    );
    assert!(!CompoundDisclosure::ScopedFsPlusHttp.message().is_empty());

    // When platform does not offer http.fetch, compound disclosure is suppressed.
    let offered_fs_only = OfferedSide {
        capabilities: set(&["fs.scoped"]),
        components: BTreeSet::new(),
    };
    let report_one = preflight(&declared, &scanned, &offered_fs_only);
    assert!(report_one.disclosures.is_empty());

    // Elevated per-user disclosure formats both explicit hosts and empty-host fallback cleanly.
    let elevated_hosts = CompoundDisclosure::UserScopedFsPlusHttp {
        http_hosts: vec!["api.example.test".to_owned(), "cdn.example.test".to_owned()],
    };
    assert_eq!(
        elevated_hosts.code(),
        "compound.exfiltration.user_fs_plus_http"
    );
    assert!(
        elevated_hosts
            .message()
            .contains("api.example.test, cdn.example.test")
    );

    let elevated_empty = CompoundDisclosure::UserScopedFsPlusHttp {
        http_hosts: Vec::new(),
    };
    assert!(
        elevated_empty
            .message()
            .contains("the destinations allowed by the effective HTTP grant")
    );
}

#[test]
fn preflight_is_pure_sorted_and_order_invariant_across_offline_replays() {
    let declared_1 = DeclaredSide {
        capabilities: set(&["z.cap", "a.cap", "m.cap"]),
        components: set(&["comp.b", "comp.a"]),
    };
    let declared_2 = DeclaredSide {
        capabilities: set(&["m.cap", "z.cap", "a.cap"]),
        components: set(&["comp.a", "comp.b"]),
    };
    let scanned_1 = ScannedSide {
        capabilities: set(&["x.cap", "a.cap"]),
        certified: false,
    };
    let scanned_2 = ScannedSide {
        capabilities: set(&["a.cap", "x.cap"]),
        certified: false,
    };
    let offered = OfferedSide {
        capabilities: set(&["a.cap"]),
        components: BTreeSet::new(),
    };

    let report_1 = preflight(&declared_1, &scanned_1, &offered);
    let report_2 = preflight(&declared_2, &scanned_2, &offered);
    assert_eq!(report_1, report_2);

    // Output disagreements are strictly sorted and deduplicated.
    let mut sorted = report_1.disagreements.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(report_1.disagreements, sorted);
}
