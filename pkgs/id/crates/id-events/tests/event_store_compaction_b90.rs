#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;

use id_core::waiting::WaitingLimits;
use id_events::event_store::{CompactionPolicy, EventStore};

#[test]
fn compact_on_empty_store_reclaims_zero_events() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 1_000).unwrap();

    let mut live_kinds = HashSet::new();
    live_kinds.insert("presence".to_owned());
    let policy = CompactionPolicy {
        live_kinds,
        retain_recent: 4,
    };

    let reclaimed = store.compact(&policy).unwrap();
    assert_eq!(reclaimed, 0);
    store.check_invariants().unwrap();
}

#[test]
fn compact_with_empty_live_kinds_is_a_noop() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 1_000).unwrap();

    let policy = CompactionPolicy {
        live_kinds: HashSet::new(),
        retain_recent: 0,
    };
    assert_eq!(store.compact(&policy).unwrap(), 0);
}

#[test]
fn compact_is_idempotent_across_repeated_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 1_000).unwrap();

    let mut live_kinds = HashSet::new();
    live_kinds.insert("cursor".to_owned());
    let policy = CompactionPolicy {
        live_kinds,
        retain_recent: 1,
    };
    assert_eq!(store.compact(&policy).unwrap(), 0);
    assert_eq!(store.compact(&policy).unwrap(), 0);
    assert!(store.check_integrity().unwrap());
}
