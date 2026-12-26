//! Defensive offline-replay verification guards for `id_caps::preflight`.
//!
//! Covers fail-closed handling of uncertified capability scans, blocking
//! enforcement when scanned reachability exceeds declared manifest scope,
//! component/capability `NotOffered` isolation, non-blocking over-declaration,
//! and deterministic ordering of pre-flight disagreement reports.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::preflight::{
    DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, Side, preflight,
};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn uncertified_scan_fails_closed_even_when_all_sets_match() {
    let declared = DeclaredSide {
        capabilities: set(&["chat.say", "time.now"]),
        components: set(&["ui.canvas"]),
    };
    let scanned = ScannedSide {
        capabilities: set(&["chat.say", "time.now"]),
        certified: false,
    };
    let offered = OfferedSide {
        capabilities: set(&["chat.say", "time.now"]),
        components: set(&["ui.canvas"]),
    };

    let report = preflight(&declared, &scanned, &offered);
    assert!(
        !report.passes(),
        "uncertified scan must fail closed even when visible capability sets match"
    );
    assert!(
        report
            .blocking()
            .any(|d| d.kind == DisagreementKind::ScanUncertified),
        "blocking disagreements must include ScanUncertified"
    );
}

#[test]
fn scanned_capability_exceeding_declared_blocks_even_if_platform_offers_it() {
    let declared = DeclaredSide {
        capabilities: set(&["chat.say"]),
        components: set(&[]),
    };
    let scanned = ScannedSide {
        capabilities: set(&["chat.say", "records.read"]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: set(&["chat.say", "records.read"]),
        components: set(&[]),
    };

    let report = preflight(&declared, &scanned, &offered);
    assert!(
        !report.passes(),
        "undeclared reachable capability must block pre-flight"
    );
    assert!(report.blocking().any(|d| {
        d.subject == "records.read"
            && d.kind == DisagreementKind::ScannedExceedsDeclared
            && !d.is_component
            && d.present_on.is_none()
    }));
}

#[test]
fn declared_not_scanned_is_advisory_while_missing_offers_and_components_block() {
    let declared = DeclaredSide {
        capabilities: set(&["chat.say", "time.now"]),
        components: set(&["ui.canvas"]),
    };
    let scanned = ScannedSide {
        capabilities: set(&["chat.say"]),
        certified: true,
    };
    let offered_all = OfferedSide {
        capabilities: set(&["chat.say", "time.now"]),
        components: set(&["ui.canvas"]),
    };

    let advisory_only = preflight(&declared, &scanned, &offered_all);
    assert!(
        advisory_only.passes(),
        "over-declared capability offered by platform must remain non-blocking"
    );
    assert!(
        advisory_only
            .disagreements
            .iter()
            .any(|d| { d.subject == "time.now" && d.kind == DisagreementKind::DeclaredNotScanned })
    );

    let offered_missing = OfferedSide {
        capabilities: set(&["chat.say"]),
        components: set(&[]),
    };
    let blocked = preflight(&declared, &scanned, &offered_missing);
    assert!(!blocked.passes());
    assert!(blocked.blocking().any(|d| {
        d.subject == "time.now"
            && d.kind == DisagreementKind::NotOffered
            && d.present_on == Some(Side::Declared)
    }));
    assert!(blocked.blocking().any(|d| {
        d.subject == "ui.canvas"
            && d.is_component
            && d.kind == DisagreementKind::ComponentNotOffered
    }));
}

#[test]
fn preflight_report_is_deterministic_and_sorted() {
    let declared = DeclaredSide {
        capabilities: set(&["z.cap", "a.cap"]),
        components: set(&["comp.b", "comp.a"]),
    };
    let scanned = ScannedSide {
        capabilities: set(&["m.cap", "a.cap"]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: set(&["a.cap"]),
        components: set(&[]),
    };

    let first = preflight(&declared, &scanned, &offered);
    let second = preflight(&declared, &scanned, &offered);
    assert_eq!(first, second);

    let mut sorted = first.disagreements.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        first.disagreements, sorted,
        "disagreements must be deterministically sorted and deduplicated"
    );
}
