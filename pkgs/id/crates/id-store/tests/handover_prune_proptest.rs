//! Property-based tests for `id_store::graph_journal_maintenance::handover_prune`
//! (Refs #4405, #20785).
//!
//! Validates retention-pin and handover/prune maintenance invariants:
//! - `JournalPinReason` canonical wire string round-trips and unknown-string rejection.
//! - `JournalRetentionPin::validate` length, blank/control-character, sequence, and expiry bounds.
//! - `JournalRetentionPin::is_active_at` fail-closed clock-regression semantics.
//! - `GraphJournalMaintenanceStore::pin_retention` monotonic tightening (`min` retain_from_seq,
//!   `max`/`None` expiry), persistence across `list_retention_pins`, and `unpin_retention`.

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

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(53).wrapping_add(7);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x3C;
    SigningKey::from_bytes(&bytes)
}

fn open_test_journal(
    dir: &std::path::Path,
    tag: &str,
) -> (GraphJournalStore, OpenedJournalGenesis) {
    let writer = key_from_seed(1);
    let witness = key_from_seed(2);
    let policy = JournalCheckpointPolicy {
        max_entries: 16,
        quorum_m: 1,
        witness_keys: BTreeSet::from([witness.verifying_key().to_bytes()]),
    };
    let genesis = JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-{tag}"),
            run_id: format!("run-{tag}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x19; 32]),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
        },
        checkpoint_policy: policy,
    }
    .sign(
        LogicalGraphId::new([1; 32]),
        "test/genesis",
        "owner",
        &writer,
    )
    .unwrap();

    let store = GraphJournalStore::open(dir.join("journal.redb")).unwrap();
    store.put_genesis(&genesis).unwrap();
    (store, genesis)
}

fn arb_reason() -> impl Strategy<Value = JournalPinReason> {
    prop_oneof![
        Just(JournalPinReason::ReplicaCursor),
        Just(JournalPinReason::RollbackWindow),
        Just(JournalPinReason::AuditHold),
        Just(JournalPinReason::GcBarrier),
        Just(JournalPinReason::OperatorHold),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn pin_reason_wire_roundtrip_and_unknown_rejection(
        reason in arb_reason(),
        bad in "[a-z0-9_-]{1,24}".prop_filter("not a valid reason", |s| {
            !matches!(
                s.as_str(),
                "replica_cursor" | "rollback_window" | "audit_hold" | "gc_barrier" | "operator_hold"
            )
        }),
    ) {
        prop_assert_eq!(JournalPinReason::parse(reason.as_str()).unwrap(), reason);
        prop_assert!(matches!(
            JournalPinReason::parse(&bad),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ));
    }

    #[test]
    fn retention_pin_validate_and_is_active_at_fail_closed(
        pin_id in "[a-zA-Z0-9._:-]{1,32}",
        retain_from_seq in 1u64..100_000,
        created in 0u64..100_000,
        delta in prop::option::of(0u64..100_000),
        now in 0u64..250_000,
        reason in arb_reason(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (_store, genesis) = open_test_journal(dir.path(), "val");
        let expires = delta.map(|d| created.saturating_add(d));
        let pin = JournalRetentionPin {
            journal_id: genesis.id,
            pin_id,
            retain_from_seq,
            reason,
            created_mono_ms: created,
            expires_at_mono_ms: expires,
        };
        prop_assert!(pin.validate().is_ok());

        // Clock regression (now < created) ALWAYS fails closed (active == true).
        if now < created {
            prop_assert!(pin.is_active_at(now));
        } else {
            match expires {
                None => prop_assert!(pin.is_active_at(now)),
                Some(exp) => prop_assert_eq!(pin.is_active_at(now), now < exp),
            }
        }
    }

    #[test]
    fn pin_retention_monotonically_tightens_and_unpins_cleanly(
        pin_id in "[a-zA-Z0-9_-]{1,24}",
        seq1 in 1u64..10_000,
        seq2 in 1u64..10_000,
        c1 in 0u64..10_000,
        c2 in 0u64..10_000,
        d1 in prop::option::of(0u64..10_000),
        d2 in prop::option::of(0u64..10_000),
        r1 in arb_reason(),
        r2 in arb_reason(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (store, genesis) = open_test_journal(dir.path(), "pin");
        let maint = GraphJournalMaintenanceStore::new(&store);

        let e1 = d1.map(|d| c1.saturating_add(d));
        let e2 = d2.map(|d| c2.saturating_add(d));

        let p1 = JournalRetentionPin {
            journal_id: genesis.id,
            pin_id: pin_id.clone(),
            retain_from_seq: seq1,
            reason: r1,
            created_mono_ms: c1,
            expires_at_mono_ms: e1,
        };
        let p2 = JournalRetentionPin {
            journal_id: genesis.id,
            pin_id: pin_id.clone(),
            retain_from_seq: seq2,
            reason: r2,
            created_mono_ms: c2,
            expires_at_mono_ms: e2,
        };

        let first = maint.pin_retention(p1).unwrap();
        prop_assert_eq!(first.retain_from_seq, seq1);

        let merged = maint.pin_retention(p2).unwrap();
        prop_assert_eq!(merged.retain_from_seq, seq1.min(seq2));
        prop_assert_eq!(merged.created_mono_ms, c1.max(c2));
        let expected_exp = match (e1, e2) {
            (None, _) | (_, None) => None,
            (Some(a), Some(b)) => Some(a.max(b).max(c1.max(c2))),
        };
        prop_assert_eq!(merged.expires_at_mono_ms, expected_exp);

        let listed = maint.list_retention_pins(&genesis.id).unwrap();
        prop_assert_eq!(listed, vec![merged]);

        // Unpin removes once, then returns false on idempotent re-unpin.
        prop_assert!(maint.unpin_retention(&genesis.id, &pin_id).unwrap());
        prop_assert!(!maint.unpin_retention(&genesis.id, &pin_id).unwrap());
        prop_assert!(maint.list_retention_pins(&genesis.id).unwrap().is_empty());
    }
}

#[test]
fn retention_pin_boundary_rejections_and_initial_maintenance_state() {
    let dir = tempfile::tempdir().unwrap();
    let (store, genesis) = open_test_journal(dir.path(), "bounds");
    let maint = GraphJournalMaintenanceStore::new(&store);

    assert!(maint.list_handovers(&genesis.id).unwrap().is_empty());
    assert!(maint.get_prune_tombstone(&genesis.id).unwrap().is_none());
    let (epoch, _policy) = maint.active_checkpoint_policy(&genesis.id).unwrap();
    assert_eq!(epoch, 0);

    // Exact MAX_RETENTION_PIN_ID_BYTES passes; +1 fails; blank & control fail; seq 0 fails; regressive expiry fails.
    let base = JournalRetentionPin {
        journal_id: genesis.id,
        pin_id: "p".repeat(MAX_RETENTION_PIN_ID_BYTES),
        retain_from_seq: 1,
        reason: JournalPinReason::OperatorHold,
        created_mono_ms: 100,
        expires_at_mono_ms: Some(100),
    };
    assert!(base.validate().is_ok());

    let too_long = JournalRetentionPin {
        pin_id: "p".repeat(MAX_RETENTION_PIN_ID_BYTES + 1),
        ..base.clone()
    };
    assert!(matches!(
        too_long.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    let blank = JournalRetentionPin {
        pin_id: "   ".to_owned(),
        ..base.clone()
    };
    assert!(matches!(
        blank.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    let ctrl = JournalRetentionPin {
        pin_id: "pin\0bad".to_owned(),
        ..base.clone()
    };
    assert!(matches!(
        ctrl.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    let seq_zero = JournalRetentionPin {
        retain_from_seq: 0,
        ..base.clone()
    };
    assert!(matches!(
        seq_zero.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    let regressive = JournalRetentionPin {
        expires_at_mono_ms: Some(99),
        ..base
    };
    assert!(matches!(
        regressive.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));
}
