//! Integration contract tests for `id_store::store_traits` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id::event_store::EventStore;
use id_core::waiting::WaitingLimits;
use id_store::range::Id as RangeId;
use id_store::store_traits::{ChainLog, SharedEventStore};
use tempfile::tempdir;

#[test]
fn chain_log_marker_and_shared_event_store_invariants() {
    let log = ChainLog;
    let json = serde_json::to_string(&log).unwrap();
    let decoded: ChainLog = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, log);

    let dir = tempdir().unwrap();
    let store =
        SharedEventStore::new(EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap());
    let cloned = store.clone();
    store.check_invariants().unwrap();
    cloned.check_invariants().unwrap();

    let missing_id: RangeId = [0x99u8; 32];
    assert!(store.range_bytes(&missing_id).unwrap().is_none());
    assert!(store.range_body(&missing_id).unwrap().is_none());
}
