#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use p2panda_core::Hash;

#[test]
fn missing_writer_set_queries_return_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 1_000).unwrap();

    let missing = Hash::digest(b"unknown-writer-set");
    assert!(store.writer_set_body(&missing).unwrap().is_none());
    assert!(store.stored_writer_set(&missing).unwrap().is_none());
    assert!(store.stored_rescind(&missing).unwrap().is_none());
}

#[test]
fn discover_writer_sets_is_empty_for_empty_store() {
    let dir = tempfile::tempdir().unwrap();
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 1_000).unwrap();

    let resolution = Hash::from_bytes([0; 32]);
    let discovered = store.discover_writer_sets(None, &resolution).unwrap();
    assert!(discovered.is_empty());
}

#[test]
fn roster_cache_starts_empty_and_zero_resolutions() {
    let dir = tempfile::tempdir().unwrap();
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 1_000).unwrap();

    assert_eq!(store.roster_resolutions(), 0);
    assert_eq!(store.roster_cache_entries(), 0);
    assert_eq!(store.roster_cache_payload_bytes(), 0);
}
