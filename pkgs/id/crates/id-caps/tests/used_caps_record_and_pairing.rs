//! Integration tests for `id_caps::used_caps::UsedCaps` record round-trips
//! and declared-capability pairing (`Refs #20792`, `Refs #20785`).
//!
//! ABI drift audit note: this suite exercises host-side capability analysis
//! in `pkgs/id/crates/id-caps/src/used_caps.rs` (`UsedCaps::new`,
//! `to_record_string`, `parse_record`, `pair_with_declared`). It runs strictly
//! on the Rust host layer above the Wasm32 guest ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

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
        BTreeSet::from(["time.now".to_owned(), "chat.say".to_owned()]),
        false,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();

    let declared = BTreeSet::from(["time.now".to_owned(), "records.read".to_owned()]);
    let pairing = used.pair_with_declared(&declared);
    assert!(!pairing.unknown_use);
    assert!(pairing.under_declared.contains("chat.say"));
    // over_declared is Some only for certified (analyzer-sealed)
    // records; an uncertified record reports None (#25003).
    assert!(pairing.over_declared.is_none());
}
