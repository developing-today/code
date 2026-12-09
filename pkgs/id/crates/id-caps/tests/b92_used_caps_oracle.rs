#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::used_caps::UsedCaps;

#[test]
fn used_caps_record_round_trips_through_json_string() {
    let used = UsedCaps::new(
        BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()]),
        true,
        BTreeSet::from(["Main.init".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();

    let encoded = used.to_record_string("demo-app");
    let (subject, decoded) = UsedCaps::parse_record(&encoded).unwrap();
    assert_eq!(subject, "demo-app");
    assert_eq!(decoded, used);
}

#[test]
fn pair_with_declared_identifies_under_and_over_declared_caps() {
    let used = UsedCaps::new(
        BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()]),
        true,
        BTreeSet::from(["Main.init".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    let declared = BTreeSet::from(["time.now".to_owned(), "kv.read".to_owned()]);
    let pairing = used.pair_with_declared(&declared);
    assert_eq!(pairing.under_declared, BTreeSet::from(["http.fetch".to_owned()]));
    assert_eq!(
        pairing.over_declared,
        Some(BTreeSet::from(["kv.read".to_owned()]))
    );
    assert!(!pairing.unknown_use);
}

#[test]
fn empty_used_caps_is_certified_pure() {
    let pure = UsedCaps::new(
        BTreeSet::new(),
        true,
        BTreeSet::from(["Main.init".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    assert!(pure.is_certified_pure());
    assert!(pure.used_impure().is_empty());
}
