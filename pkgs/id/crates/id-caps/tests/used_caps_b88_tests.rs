#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::ProviderRegistry;

#[test]
fn used_caps_rejects_empty_entry_points_and_certified_partial() {
    let empty_ep = UsedCaps::new(
        BTreeSet::new(),
        true,
        BTreeSet::new(),
        false,
        BTreeSet::new(),
    );
    assert!(empty_ep.is_err());

    let certified_partial = UsedCaps::new(
        BTreeSet::new(),
        true,
        BTreeSet::from(["main".to_owned()]),
        true,
        BTreeSet::new(),
    );
    assert!(certified_partial.is_err());
}

#[test]
fn used_caps_empty_certified_is_pure_and_round_trips_record() {
    let uc = UsedCaps::new(
        BTreeSet::new(),
        true,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();

    assert!(uc.certified());
    assert!(!uc.partial());
    assert!(uc.used().is_empty());
    assert!(uc.is_certified_pure());

    let record_str = uc.to_record_string("world-pure");
    let (subject, parsed) = UsedCaps::parse_record(&record_str).unwrap();
    assert_eq!(subject, "world-pure");
    assert_eq!(parsed, uc);
}

#[test]
fn used_caps_pair_with_declared_identifies_under_and_over_declared() {
    let first_cap = ProviderRegistry::default()
        .all()
        .next()
        .unwrap()
        .name
        .to_owned();
    let uc = UsedCaps::new(
        BTreeSet::from([first_cap.clone()]),
        true,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();

    let pairing_missing = uc.pair_with_declared(&BTreeSet::new());
    assert!(pairing_missing.under_declared.contains(&first_cap));
    assert!(!pairing_missing.unknown_use);
    assert_eq!(pairing_missing.over_declared, Some(BTreeSet::new()));

    let declared = BTreeSet::from([first_cap, "extra.unused".to_owned()]);
    let pairing_over = uc.pair_with_declared(&declared);
    assert!(pairing_over.under_declared.is_empty());
    assert_eq!(
        pairing_over.over_declared,
        Some(BTreeSet::from(["extra.unused".to_owned()]))
    );
}
