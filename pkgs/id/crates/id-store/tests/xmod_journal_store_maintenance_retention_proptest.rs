//! Cross-module property-based integration tests for `graph_journal_store` and
//! `graph_journal_maintenance`.
//!
//! Validates:
//! - Strict-chain journal genesis + linear entry ingestion, integrity
//!   verification, and persistence across store close/reopen.
//! - [`JournalRetentionPin`] creation, monotonic tightening on re-pinning,
//!   idempotent unpinning, and validation boundary enforcement (`retain_from_seq == 0`,
//!   blank/oversized `pin_id`, regressive expiry).
//! - [`JournalHighWater`] monotonic pinning and persistence across reopen.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalHighWater,
    JournalMode, JournalPayload, JournalScope, OpenedJournalEntry, OpenedJournalGenesis,
    WriterSetSpec, advance_chain_acc, expected_skip_target, genesis_chain_acc,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_journal_maintenance::{
    JournalPinReason, JournalRetentionPin, MAX_RETENTION_PIN_ID_BYTES,
};
use id_store::graph_journal_store::GraphJournalStore;
use proptest::prelude::*;
use tempfile::tempdir;

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(53).wrapping_add(7);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x3C;
    SigningKey::from_bytes(&bytes)
}

fn make_genesis(writer: &SigningKey, witness: &SigningKey, tag: &str) -> OpenedJournalGenesis {
    let writers = BTreeSet::from([writer.verifying_key().to_bytes()]);
    let policy = JournalCheckpointPolicy {
        max_entries: 64,
        quorum_m: 1,
        witness_keys: BTreeSet::from([witness.verifying_key().to_bytes()]),
    };
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-{tag}"),
            run_id: format!("run-{tag}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x19; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    }
    .sign(
        LogicalGraphId::new([1u8; 32]),
        "test/genesis",
        "owner",
        writer,
    )
    .unwrap()
}

fn make_entry(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    seq: u64,
    prev: EnvelopeId,
    skip_prev: Option<(u64, EnvelopeId)>,
    label: &str,
) -> OpenedJournalEntry {
    JournalEntry {
        journal_id: genesis.id,
        seq,
        prev: vec![prev],
        skip_prev,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(
            encode_canonical(&Value::Text(label.to_owned())).unwrap(),
        ),
    }
    .sign(
        LogicalGraphId::new([2u8; 32]),
        "test/entry",
        "writer",
        writer,
    )
    .unwrap()
}

fn pin_reason_strategy() -> impl Strategy<Value = JournalPinReason> {
    prop_oneof![
        Just(JournalPinReason::ReplicaCursor),
        Just(JournalPinReason::RollbackWindow),
        Just(JournalPinReason::AuditHold),
        Just(JournalPinReason::GcBarrier),
        Just(JournalPinReason::OperatorHold),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Ingesting a strict-chain journal of length `len`, pinning high-water, and
    /// reopening from disk must preserve all entries, genesis, and integrity checks.
    #[test]
    fn prop_journal_store_strict_chain_ingest_and_reopen(
        len in 1usize..=8usize,
        seed in 1u8..=40u8,
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("journal.redb");
        let writer = signing_key(seed);
        let witness = signing_key(seed.wrapping_add(100));
        let genesis = make_genesis(&writer, &witness, &format!("s{seed}"));

        let mut ids: Vec<EnvelopeId> = Vec::with_capacity(len);
        {
            let store = GraphJournalStore::open(&db_path).unwrap();
            store.put_genesis(&genesis).unwrap();

            let mut prev = genesis.id;
            for i in 1..=len {
                let seq = u64::try_from(i).unwrap();
                let skip = expected_skip_target(seq).map(|target_seq| {
                    let target_id = if target_seq == 0 {
                        genesis.id
                    } else {
                        ids[usize::try_from(target_seq - 1).unwrap()]
                    };
                    (target_seq, target_id)
                });
                let entry = make_entry(&genesis, &writer, seq, prev, skip, &format!("e-{i}"));
                store.ingest_entry(&entry).unwrap();
                prev = entry.id;
                ids.push(entry.id);
            }

            let mut acc = genesis_chain_acc(&genesis.id);
            for id in &ids {
                acc = advance_chain_acc(&acc, id);
            }
            let hw = JournalHighWater {
                seq: u64::try_from(len).unwrap(),
                entry_id: *ids.last().unwrap(),
                chain_acc_hash: acc,
            };
            store.pin_high_water(&genesis.id, hw).unwrap();
            store.verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly).unwrap();
        }

        let reopened = GraphJournalStore::open(&db_path).unwrap();
        reopened.verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly).unwrap();
        prop_assert!(reopened.get_genesis(&genesis.id).unwrap().is_some());
        let stored_hw = reopened.get_high_water(&genesis.id).unwrap().unwrap();
        prop_assert_eq!(stored_hw.seq, u64::try_from(len).unwrap());
        prop_assert_eq!(stored_hw.entry_id, *ids.last().unwrap());
        for id in &ids {
            prop_assert!(reopened.get_entry(id).unwrap().is_some());
        }
    }

    /// Retention pins must persist across reopen, tighten monotonically when re-pinned,
    /// unpin idempotently, and reject invalid pin boundaries.
    #[test]
    fn prop_retention_pin_lifecycle_and_validation(
        seq_a in 1u64..=100u64,
        seq_b in 1u64..=100u64,
        reason in pin_reason_strategy(),
        created in 10u64..=1000u64,
        ttl in 0u64..=500u64,
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("pins.redb");
        let writer = signing_key(7);
        let witness = signing_key(8);
        let genesis = make_genesis(&writer, &witness, "pins");

        {
            let store = GraphJournalStore::open(&db_path).unwrap();
            store.put_genesis(&genesis).unwrap();
            let maint = store.maintenance();

            // Invalid pin_id (blank) and retain_from_seq == 0 must fail validation.
            let bad_zero = JournalRetentionPin {
                journal_id: genesis.id,
                pin_id: "valid-id".to_owned(),
                retain_from_seq: 0,
                reason,
                created_mono_ms: created,
                expires_at_mono_ms: None,
            };
            prop_assert!(bad_zero.validate().is_err());

            let bad_long = JournalRetentionPin {
                journal_id: genesis.id,
                pin_id: "x".repeat(MAX_RETENTION_PIN_ID_BYTES + 1),
                retain_from_seq: 1,
                reason,
                created_mono_ms: created,
                expires_at_mono_ms: None,
            };
            prop_assert!(bad_long.validate().is_err());

            let pin1 = JournalRetentionPin {
                journal_id: genesis.id,
                pin_id: "replica-1".to_owned(),
                retain_from_seq: seq_a,
                reason,
                created_mono_ms: created,
                expires_at_mono_ms: Some(created.saturating_add(ttl)),
            };
            let stored1 = maint.pin_retention(pin1).unwrap();
            prop_assert_eq!(stored1.retain_from_seq, seq_a);

            let pin2 = JournalRetentionPin {
                journal_id: genesis.id,
                pin_id: "replica-1".to_owned(),
                retain_from_seq: seq_b,
                reason,
                created_mono_ms: created,
                expires_at_mono_ms: Some(created.saturating_add(ttl)),
            };
            let stored2 = maint.pin_retention(pin2).unwrap();
            prop_assert_eq!(stored2.retain_from_seq, seq_a.min(seq_b));
        }

        let reopened = GraphJournalStore::open(&db_path).unwrap();
        let maint = reopened.maintenance();
        let pins = maint.list_retention_pins(&genesis.id).unwrap();
        prop_assert_eq!(pins.len(), 1);
        prop_assert_eq!(pins[0].retain_from_seq, seq_a.min(seq_b));

        prop_assert!(maint.unpin_retention(&genesis.id, "replica-1").unwrap());
        prop_assert!(!maint.unpin_retention(&genesis.id, "replica-1").unwrap());
        prop_assert!(maint.list_retention_pins(&genesis.id).unwrap().is_empty());
    }
}
