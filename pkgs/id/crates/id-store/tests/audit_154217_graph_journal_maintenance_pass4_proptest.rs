//! Property-based tests for `id_store::graph_journal_maintenance` (Pass 4 audit, run 154217).
//!
//! Refs #27653.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::{
    JournalCheckpointPolicy, JournalGenesis, JournalMode, JournalScope, OpenedJournalGenesis,
    WriterSetSpec,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_journal_maintenance::{
    GraphJournalMaintenanceStore, JournalMaintenanceError, JournalPinReason, JournalRetentionPin,
    MAX_RETENTION_PIN_ID_BYTES,
};
use id_store::graph_journal_store::GraphJournalStore;
use proptest::prelude::*;
use tempfile::tempdir;

fn arb_pin_reason() -> impl Strategy<Value = JournalPinReason> {
    prop_oneof![
        Just(JournalPinReason::ReplicaCursor),
        Just(JournalPinReason::RollbackWindow),
        Just(JournalPinReason::AuditHold),
        Just(JournalPinReason::GcBarrier),
        Just(JournalPinReason::OperatorHold),
    ]
}

fn arb_valid_pin_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,48}"
}

fn make_test_genesis(seed: [u8; 32], tag: &str) -> OpenedJournalGenesis {
    let key = SigningKey::from_bytes(&seed);
    let mut writers = BTreeSet::new();
    writers.insert(key.verifying_key().to_bytes());
    let policy = JournalCheckpointPolicy {
        max_entries: 16,
        quorum_m: 1,
        // witness_keys is BTreeSet<[u8; 32]> (cf. src/graph_journal_store.rs:1311).
        witness_keys: BTreeSet::from([key.verifying_key().to_bytes()]),
    };
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-{tag}"),
            run_id: format!("run-{tag}"),
        },
        // Production variant is StrictChain (id-core graph/journal.rs:251-253).
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x2A; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    }
    .sign(
        LogicalGraphId::new([0x11; 32]),
        "test/genesis",
        "owner",
        &key,
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_pin_reason_wire_roundtrip_and_reject_unknown(
        reason in arb_pin_reason(),
        unknown in "[a-z_]{1,24}".prop_filter("not a known reason", |s| {
            !matches!(
                s.as_str(),
                "replica_cursor"
                    | "rollback_window"
                    | "audit_hold"
                    | "gc_barrier"
                    | "operator_hold"
            )
        }),
    ) {
        let parsed = JournalPinReason::parse(reason.as_str()).unwrap();
        prop_assert_eq!(parsed, reason);
        prop_assert!(matches!(
            JournalPinReason::parse(&unknown),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ));
    }

    #[test]
    fn prop_retention_pin_validate_boundaries(
        seed in any::<[u8; 32]>(),
        pin_id in arb_valid_pin_id(),
        retain_from_seq in 1u64..10_000,
        reason in arb_pin_reason(),
        created_mono_ms in 1u64..1_000_000,
        delta in 0u64..1_000_000,
    ) {
        let genesis = make_test_genesis(seed, "bounds");
        let valid = JournalRetentionPin {
            journal_id: genesis.id,
            pin_id: pin_id.clone(),
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: Some(created_mono_ms + delta),
        };
        prop_assert!(valid.validate().is_ok());

        // retain_from_seq == 0 rejected
        let mut zero_seq = valid.clone();
        zero_seq.retain_from_seq = 0;
        prop_assert!(matches!(
            zero_seq.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        // Regressive expiry rejected
        let mut bad_exp = valid.clone();
        bad_exp.expires_at_mono_ms = Some(created_mono_ms - 1);
        prop_assert!(matches!(
            bad_exp.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        // Blank pin_id rejected
        let mut blank = valid.clone();
        blank.pin_id = "   ".to_owned();
        prop_assert!(matches!(
            blank.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        // Overlong pin_id rejected
        let mut overlong = valid.clone();
        overlong.pin_id = "a".repeat(MAX_RETENTION_PIN_ID_BYTES + 1);
        prop_assert!(matches!(
            overlong.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        // Control character in pin_id rejected
        let mut ctrl = valid;
        ctrl.pin_id = format!("{pin_id}\n");
        prop_assert!(matches!(
            ctrl.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));
    }

    #[test]
    fn prop_retention_pin_is_active_at_fail_closed_clock_regression(
        seed in any::<[u8; 32]>(),
        created_mono_ms in 1u64..100_000,
        ttl in 0u64..100_000,
        now_mono_ms in 0u64..250_000,
        reason in arb_pin_reason(),
    ) {
        let genesis = make_test_genesis(seed, "clock");
        let indefinite = JournalRetentionPin {
            journal_id: genesis.id,
            pin_id: "indef".to_owned(),
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(indefinite.is_active_at(now_mono_ms));

        let exp = created_mono_ms + ttl;
        let expiring = JournalRetentionPin {
            expires_at_mono_ms: Some(exp),
            ..indefinite
        };
        if now_mono_ms < created_mono_ms {
            // Fail closed on monotonic clock regression
            prop_assert!(expiring.is_active_at(now_mono_ms));
        } else {
            prop_assert_eq!(expiring.is_active_at(now_mono_ms), now_mono_ms < exp);
        }
    }

    #[test]
    fn prop_store_retention_pin_monotonic_tightening_and_reopen(
        seed in any::<[u8; 32]>(),
        pin_id in arb_valid_pin_id(),
        seq1 in 1u64..500,
        seq2 in 1u64..500,
        c1 in 10u64..5_000,
        c2 in 10u64..5_000,
        d1 in 0u64..5_000,
        d2 in 0u64..5_000,
        r1 in arb_pin_reason(),
        r2 in arb_pin_reason(),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("maint_pin.redb");
        let genesis = make_test_genesis(seed, "persist");

        {
            let store = GraphJournalStore::open(&db_path).unwrap();
            store.put_genesis(&genesis).unwrap();
            let maint = GraphJournalMaintenanceStore::new(&store);

            let p1 = JournalRetentionPin {
                journal_id: genesis.id,
                pin_id: pin_id.clone(),
                retain_from_seq: seq1,
                reason: r1,
                created_mono_ms: c1,
                expires_at_mono_ms: Some(c1 + d1),
            };
            let first = maint.pin_retention(p1).unwrap();
            prop_assert_eq!(first.retain_from_seq, seq1);

            let p2 = JournalRetentionPin {
                journal_id: genesis.id,
                pin_id: pin_id.clone(),
                retain_from_seq: seq2,
                reason: r2,
                created_mono_ms: c2,
                expires_at_mono_ms: Some(c2 + d2),
            };
            let merged = maint.pin_retention(p2).unwrap();
            let expected_created = c1.max(c2);
            let expected_exp = (c1 + d1).max(c2 + d2).max(expected_created);
            prop_assert_eq!(merged.retain_from_seq, seq1.min(seq2));
            prop_assert_eq!(merged.created_mono_ms, expected_created);
            prop_assert_eq!(merged.expires_at_mono_ms, Some(expected_exp));
            prop_assert_eq!(merged.reason, r2);
        }

        // Reopen and verify persistence + idempotent unpin
        let reopened = GraphJournalStore::open(&db_path).unwrap();
        let maint = GraphJournalMaintenanceStore::new(&reopened);
        let listed = maint.list_retention_pins(&genesis.id).unwrap();
        prop_assert_eq!(listed.len(), 1);
        prop_assert_eq!(listed[0].retain_from_seq, seq1.min(seq2));
        prop_assert!(maint.unpin_retention(&genesis.id, &pin_id).unwrap());
        prop_assert!(!maint.unpin_retention(&genesis.id, &pin_id).unwrap());
        prop_assert!(maint.list_retention_pins(&genesis.id).unwrap().is_empty());
    }

    #[test]
    fn prop_store_missing_genesis_fail_closed(
        seed in any::<[u8; 32]>(),
        pin_id in arb_valid_pin_id(),
        reason in arb_pin_reason(),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("missing_genesis.redb");
        let genesis = make_test_genesis(seed, "missing");
        let store = GraphJournalStore::open(&db_path).unwrap();
        let maint = GraphJournalMaintenanceStore::new(&store);

        let pin = JournalRetentionPin {
            journal_id: genesis.id,
            pin_id,
            retain_from_seq: 1,
            reason,
            created_mono_ms: 100,
            expires_at_mono_ms: None,
        };
        prop_assert!(matches!(
            maint.pin_retention(pin),
            Err(JournalMaintenanceError::GenesisNotFound(_))
        ));
        prop_assert!(maint.list_retention_pins(&genesis.id).unwrap().is_empty());
        prop_assert!(maint.list_handovers(&genesis.id).unwrap().is_empty());
        prop_assert!(maint.get_prune_tombstone(&genesis.id).unwrap().is_none());
        prop_assert!(maint.list_writer_fences(&genesis.id).unwrap().is_empty());
        prop_assert!(maint.list_fork_resolutions(&genesis.id).unwrap().is_empty());
    }
}
