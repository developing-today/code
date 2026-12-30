#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Validity};
use p2panda_core::Hash;

#[test]
fn empty_store_reports_unknown_validity_for_absent_hashes() {
    let dir = tempfile::tempdir().unwrap();
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 1_000).unwrap();

    let absent = Hash::digest(b"not-present");
    assert_eq!(store.validity_now(&absent).unwrap(), Validity::Unknown);
    assert!(!store.event_applied(&absent).unwrap());
    assert!(store.event_by_id(&absent).unwrap().is_none());
}

#[test]
fn empty_store_passes_invariants_and_integrity_checks() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 2_000).unwrap();

    store.check_invariants().unwrap();
    assert!(store.check_integrity().unwrap());
    assert!(store.chains().unwrap().is_empty());
    assert!(store.waiting_ids().unwrap().is_empty());
}

#[test]
fn validity_variants_are_distinct() {
    assert_ne!(Validity::Applies, Validity::Unknown);
    assert_ne!(Validity::Forked, Validity::Voided);
    assert_ne!(Validity::Applies, Validity::Forked);
}
