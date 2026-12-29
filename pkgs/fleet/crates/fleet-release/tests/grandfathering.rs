//! Grandfathering tests against the real `git ls-remote --tags origin`
//! snapshot in `tests/fixtures/origin_tags.txt` (captured 2026-12-19).

use std::collections::{BTreeMap, BTreeSet};

use fleet_release::grammar::{Sha, UnitName};
use fleet_release::grandfather::{
    LegacyTagClass, classify_tag_name, default_grandfathered, parse_ls_remote_lines,
};
use fleet_release::ledger::LedgerState;
use fleet_release::plan::TagState;
use fleet_release::store::{RawTag, RepoSnapshot};
use fleet_release::version::Core;

const ORIGIN_TAGS: &str = include_str!("fixtures/origin_tags.txt");

#[test]
fn real_origin_tags_grandfather_only_mcpx() {
    let rows = parse_ls_remote_lines(ORIGIN_TAGS);
    assert!(!rows.is_empty());

    let mut tag_oids: BTreeMap<String, String> = BTreeMap::new();
    let mut peeled: BTreeMap<String, String> = BTreeMap::new();
    for (name, oid, is_peeled) in rows {
        if is_peeled {
            peeled.insert(name, oid);
        } else {
            tag_oids.insert(name, oid);
        }
    }

    let mut raw_tags = BTreeMap::new();
    for (name, oid) in &tag_oids {
        let commit_hex = peeled.get(name).unwrap_or(oid);
        let commit = Sha::full(commit_hex).expect("40 hex");
        let annotated = peeled.contains_key(name);
        let annotation = if name == "mcpx/v0.1.0" {
            Some("mcpx v0.1.0 — first release (#1881)".to_string())
        } else {
            None
        };
        raw_tags.insert(
            name.clone(),
            RawTag {
                tag_oid: oid.clone(),
                commit,
                annotated,
                annotation,
            },
        );
    }

    let snap = RepoSnapshot {
        tags: raw_tags,
        main_head: Sha::full(&"0".repeat(40)).unwrap(),
        ledger_tip: None,
        ledger: LedgerState::empty(),
    };
    let grand = default_grandfathered();
    let known: BTreeSet<UnitName> = BTreeSet::new();
    let (ts, _) = TagState::build(&snap, &known, &grand);

    // Exactly one conforming grandfathered line: mcpx/v0.1.0.
    assert_eq!(ts.total_tag_count(), 1);
    let mcpx = UnitName::new("mcpx").unwrap();
    let (core, tag) = ts.last_clean(&mcpx).expect("mcpx grandfathered");
    assert_eq!(core, Core::new(1, 0));
    assert_eq!(
        tag.commit.as_str(),
        "c90fcbc779c09c14d0769a2a1b2061c37e514221"
    );

    // Fleet and repo lines MUST be empty (first deploy starts at 0.1.0).
    assert!(ts.last_clean(&UnitName::new("fleet").unwrap()).is_none());
    assert!(ts.last_clean(&UnitName::repo()).is_none());
    assert!(ts.last_clean(&UnitName::new("id").unwrap()).is_none());

    // Forged mcpx/v0.1.0 at a DIFFERENT commit MUST be rejected.
    let mut forged = snap;
    forged.tags.get_mut("mcpx/v0.1.0").unwrap().commit = Sha::full(&"f".repeat(40)).unwrap();
    let (ts_forged, _) = TagState::build(&forged, &known, &grand);
    assert_eq!(ts_forged.total_tag_count(), 0, "forged commit rejected");
}

#[test]
fn legacy_tag_series_classified_correctly() {
    assert_eq!(classify_tag_name("mcpx/v0.1.0"), LegacyTagClass::Conforming);
    assert_eq!(
        classify_tag_name("fleet-static-dcfb358"),
        LegacyTagClass::FleetStaticPin
    );
    assert_eq!(
        classify_tag_name("pm-console-android-v21958568"),
        LegacyTagClass::PmConsoleAndroid
    );
    assert_eq!(
        classify_tag_name("pm-console-android"),
        LegacyTagClass::PmConsoleAndroid
    );
    assert_eq!(
        classify_tag_name("id-launchpad-v0.10.1"),
        LegacyTagClass::IdLaunchpadLegacy
    );
    assert_eq!(
        classify_tag_name("id-launchpad-android"),
        LegacyTagClass::IdLaunchpadLegacy
    );
    assert_eq!(classify_tag_name("v1.2.7"), LegacyTagClass::BareVPrefix);
    assert_eq!(
        classify_tag_name("v1.2.3-test.beta-1"),
        LegacyTagClass::BareVPrefix
    );
    assert_eq!(
        classify_tag_name("archive/2026-10-27/overlaypkg"),
        LegacyTagClass::Archive
    );
    assert_eq!(
        classify_tag_name("cf9-follow-main-baseline-20261126"),
        LegacyTagClass::Baseline
    );
}
