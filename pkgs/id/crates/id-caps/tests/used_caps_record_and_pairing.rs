#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::used_caps::UsedCaps;

#[test]
fn used_caps_record_round_trip_and_purity_partition() {
    // #25003: certified records are sealed by the analyzer; an
    // externally built record is uncertified.
    let used = UsedCaps::new(
        BTreeSet::new(),
        false,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    assert!(!used.certified());
    assert!(!used.is_certified_pure());
    assert!(used.used_impure().is_empty());

    let record_str = used.to_record_string("world:demo");
    let (subject, parsed) = UsedCaps::parse_record(&record_str).unwrap();
    assert_eq!(subject, "world:demo");
    assert_eq!(parsed, used);
    assert!(used.to_record("world:demo").is_object());
}

#[test]
fn pair_with_declared_detects_under_and_over_declarations() {
    let used = UsedCaps::new(
        BTreeSet::from(["time.now".to_owned(), "chat.post".to_owned()]),
        false,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();

    let declared = BTreeSet::from(["time.now".to_owned(), "records.read".to_owned()]);
    let pairing = used.pair_with_declared(&declared);
    assert!(!pairing.unknown_use);
    assert!(pairing.under_declared.contains("chat.post"));
    // over_declared is Some only for certified (analyzer-sealed)
    // records; an uncertified record reports None (#25003).
    assert!(pairing.over_declared.is_none());
}
