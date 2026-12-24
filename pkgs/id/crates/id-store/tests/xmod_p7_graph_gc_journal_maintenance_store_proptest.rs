#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Phase 7 cross-module property-based tests for `graph_gc`,
//! `graph_journal_maintenance`, and `graph_journal_store` (`Refs #4405`).

use id_core::graph::journal::JournalId;
use id_store::graph_gc::{
    GcError, PHYSICAL_DELETION_ENABLED, ReferenceIndex, RetentionPolicy,
};
use id_store::graph_journal_maintenance::{
    JournalPinReason, JournalRetentionPin, MAX_RETENTION_PIN_ID_BYTES,
};
use id_store::graph_journal_store::{GraphJournalStore, JOURNAL_STORE_SCHEMA_VERSION};
use proptest::prelude::*;
use tempfile::tempdir;

fn safe_pin_id(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')], min..=max)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #[test]
    fn graph_gc_reference_tombstone_and_retention_invariants(
        obj in any::<[u8; 32]>(),
        ref_id in any::<[u8; 32]>(),
        tombstone_tick in 0u64..=10_000,
        min_age in 1u64..=5_000,
    ) {
        prop_assert!(!PHYSICAL_DELETION_ENABLED, "assertion failed");
        let mut idx = ReferenceIndex::new();
        prop_assert_eq!(idx.object_count(), 0);
        prop_assert_eq!(idx.tombstone(&obj, tombstone_tick), Err(GcError::UnknownObject(obj)));

        idx.add_reference(obj, ref_id, 0, 0);
        prop_assert!(idx.contains(&obj), "assertion failed");
        prop_assert!(idx.is_referenced(&obj), "assertion failed");
        // Live referenced object cannot be tombstoned.
        prop_assert_eq!(idx.tombstone(&obj, tombstone_tick), Err(GcError::StillReferenced(obj)));

        // Removing the reference allows tombstoning.
        prop_assert!(idx.remove_reference(&obj, &ref_id), "assertion failed");
        prop_assert!(!idx.is_referenced(&obj), "assertion failed");
        let _fence = idx.tombstone(&obj, tombstone_tick).unwrap();

        let policy = RetentionPolicy::new(0, min_age);
        // Before min_age ticks elapse, object must NOT be collectable.
        let plan_early = idx.plan(&policy, tombstone_tick + min_age - 1);
        prop_assert!(!plan_early.collectable().contains(&obj), "assertion failed");

        // Once min_age ticks elapse (and min_generations=0), object becomes collectable.
        let plan_ready = idx.plan(&policy, tombstone_tick + min_age);
        prop_assert!(plan_ready.collectable().contains(&obj), "assertion failed");

        // Explicit retention hold overrides collectability until until_tick.
        prop_assert!(idx.retain_until(&obj, tombstone_tick + min_age + 10), "assertion failed");
        let plan_held = idx.plan(&policy, tombstone_tick + min_age);
        prop_assert!(!plan_held.collectable().contains(&obj), "assertion failed");
    }

    #[test]
    fn journal_pin_reason_and_retention_pin_fail_closed_invariants(
        pin_id in safe_pin_id(1, 48),
        retain_from_seq in 1u64..=100_000,
        created in 10u64..=10_000,
        ttl in 1u64..=5_000,
        bad_reason in "[a-z]{15,24}",
        extra in 1usize..=32,
    ) {
        for reason in [
            JournalPinReason::ReplicaCursor,
            JournalPinReason::RollbackWindow,
            JournalPinReason::AuditHold,
            JournalPinReason::GcBarrier,
            JournalPinReason::OperatorHold,
        ] {
            prop_assert_eq!(JournalPinReason::parse(reason.as_str()).unwrap(), reason);
        }
        prop_assert!(JournalPinReason::parse(&bad_reason).is_err(), "assertion failed");

        let journal_id = JournalId::from_content_id([0x42u8; 32]);
        let pin = JournalRetentionPin {
            journal_id,
            pin_id: pin_id.clone(),
            retain_from_seq,
            reason: JournalPinReason::GcBarrier,
            created_mono_ms: created,
            expires_at_mono_ms: Some(created + ttl),
        };
        prop_assert!(pin.validate().is_ok(), "assertion failed");
        // Clock regression (< created) must fail closed as active.
        prop_assert!(pin.is_active_at(created - 1), "assertion failed");
        prop_assert!(pin.is_active_at(created), "assertion failed");
        prop_assert!(pin.is_active_at(created + ttl - 1), "assertion failed");
        prop_assert!(!pin.is_active_at(created + ttl), "assertion failed");

        // Invalid pins: seq == 0, blank pin_id, oversize pin_id, regressive expiry.
        let mut zero_seq = pin.clone();
        zero_seq.retain_from_seq = 0;
        prop_assert!(zero_seq.validate().is_err(), "assertion failed");

        let mut oversize = pin.clone();
        oversize.pin_id = "p".repeat(MAX_RETENTION_PIN_ID_BYTES + extra);
        prop_assert!(oversize.validate().is_err(), "assertion failed");

        let mut regressive = pin;
        regressive.expires_at_mono_ms = Some(created - 1);
        prop_assert!(regressive.validate().is_err(), "assertion failed");
    }
}

#[test]
fn graph_journal_store_opens_verifies_and_reopens_cleanly() {
    assert_eq!(JOURNAL_STORE_SCHEMA_VERSION, 1);
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("graph_journal.redb");
    let store = GraphJournalStore::open(&db_path).unwrap();
    let jid = JournalId::from_content_id([0x11u8; 32]);
    assert!(store.get_genesis(&jid).unwrap().is_none());
    assert!(store.get_high_water(&jid).unwrap().is_none());
    drop(store);
    let reopened = GraphJournalStore::open(&db_path).unwrap();
    assert!(reopened.get_genesis(&jid).unwrap().is_none());
}
