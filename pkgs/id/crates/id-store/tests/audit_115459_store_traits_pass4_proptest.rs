//! Property-based audit suite for `id_store::store_traits` (Pass 4, run 115459).
//!
//! Audited module: `pkgs/id/crates/id-store/src/store_traits.rs`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id::event_store::EventStore;
use id_core::waiting::WaitingLimits;
use id_store::range::Id as RangeId;
use id_store::store_traits::{ChainLog, SharedEventStore, TraitStoreError};
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn shared_event_store_clones_share_state_and_empty_lookups_return_none(
        probe_ids in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        now_ms in 0u64..=1_000_000,
    ) {
        let dir = tempdir().unwrap();
        let store = SharedEventStore::new(
            EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap(),
        );
        let cloned = store.clone();

        prop_assert!(store.check_invariants().is_ok());
        prop_assert!(cloned.check_invariants().is_ok());
        prop_assert!(store.range_entries().unwrap().is_empty());

        let empty_outcomes = store.ingest_batch(&[], now_ms).unwrap();
        prop_assert!(empty_outcomes.is_empty());
        let empty_body_outcomes = cloned.range_ingest_with_bodies(Vec::new(), now_ms).unwrap();
        prop_assert!(empty_body_outcomes.is_empty());

        for id in probe_ids {
            let rid: RangeId = id;
            prop_assert!(store.range_bytes(&rid).unwrap().is_none());
            prop_assert!(cloned.range_body(&rid).unwrap().is_none());
        }
    }

    #[test]
    fn shared_event_store_read_and_write_closures_propagate_values_and_errors(
        val in any::<u64>(),
        trigger_err in any::<bool>(),
    ) {
        let dir = tempdir().unwrap();
        let store = SharedEventStore::new(
            EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap(),
        );

        let read_res: Result<u64, TraitStoreError> = store.read(|_s| {
            if trigger_err {
                Err(TraitStoreError::Stalled)
            } else {
                Ok(val)
            }
        });
        let write_res: Result<u64, TraitStoreError> = store.write(|_s| {
            if trigger_err {
                Err(TraitStoreError::Poisoned)
            } else {
                Ok(val.wrapping_add(1))
            }
        });

        if trigger_err {
            prop_assert!(matches!(read_res, Err(TraitStoreError::Stalled)));
            prop_assert!(matches!(write_res, Err(TraitStoreError::Poisoned)));
        } else {
            prop_assert_eq!(read_res.unwrap(), val);
            prop_assert_eq!(write_res.unwrap(), val.wrapping_add(1));
        }
    }

    #[test]
    fn chain_log_serde_roundtrip_is_deterministic(
        _seed in any::<u8>(),
    ) {
        let log = ChainLog;
        let json = serde_json::to_string(&log).unwrap();
        let decoded: ChainLog = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, log);
        prop_assert_eq!(format!("{log:?}"), "ChainLog");
    }
}
