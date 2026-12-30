#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::used_caps::UsedCaps;

#[test]
fn used_caps_record_round_trips_through_json_string() {
    let used = UsedCaps::new(
        BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()]),
        false,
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
        false,
        BTreeSet::from(["Main.init".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    let declared = BTreeSet::from(["time.now".to_owned(), "kv.read".to_owned()]);
    let pairing = used.pair_with_declared(&declared);
    assert_eq!(
        pairing.under_declared,
        BTreeSet::from(["http.fetch".to_owned()])
    );
    // Contract #25003: over_declared is only computed for certified
    // records; an uncertified record reports None (unknown).
    assert_eq!(pairing.over_declared, None);
    assert!(!pairing.unknown_use);
}

#[test]
fn empty_used_caps_is_certified_pure() {
    // Contract #25003: certified records are sealed by the analyzer; the
    // public constructor refuses certified = true, and an uncertified
    // empty record is never certified-pure.
    assert!(
        UsedCaps::new(
            BTreeSet::new(),
            true,
            BTreeSet::from(["Main.init".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .is_err()
    );
    let pure = UsedCaps::new(
        BTreeSet::new(),
        false,
        BTreeSet::from(["Main.init".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    assert!(!pure.is_certified_pure());
    assert!(pure.used_impure().is_empty());
}
