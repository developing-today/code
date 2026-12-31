#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::graph_journal_store`.
//!
//! Covers:
//! - `put_genesis` idempotency (`Inserted` -> `AlreadyPresent`) and `get_genesis` round-trip.
//! - Linear strict-chain `ingest_entry` idempotency, `get_entry` round-trip, `open_journal`
//!   full-chain replay (`JournalStatus::Clean`), and `verify_integrity`.
//! - Anti-spam isolation: unauthorized signed entries claiming a valid `prev` never pollute
//!   `authorized_successors` or `open_journal` replay.
//! - `pin_high_water` / `get_high_water` persistence across reopen.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalHighWater,
    JournalMode, JournalPayload, JournalScope, JournalStatus, WriterSetSpec,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_journal_store::{GraphJournalStore, IngestOutcome};
use proptest::prelude::*;
use tempfile::tempdir;

fn inline_cbor(n: u64) -> JournalPayload {
    JournalPayload::InlineCbor(encode_canonical(&Value::UInt(n)).unwrap())
}

fn sign_genesis(
    graph: LogicalGraphId,
    writer: &SigningKey,
    world_id: &str,
    run_id: &str,
) -> id_core::graph::journal::OpenedJournalGenesis {
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: world_id.to_owned(),
            run_id: run_id.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"audit-mod"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 16,
            quorum_m: 0,
            witness_keys: BTreeSet::new(),
        },
    }
    .sign(graph, "audit-ctx", "writer", writer)
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn genesis_and_strict_chain_entries_round_trip_and_replay_cleanly(
        graph_bytes in any::<[u8; 32]>(),
        writer_seed in any::<[u8; 32]>(),
        payloads in prop::collection::vec(any::<u64>(), 1..8),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("journal.redb");
        let store = GraphJournalStore::open(&db_path).unwrap();
        let graph = LogicalGraphId::new(graph_bytes);
        let writer = SigningKey::from_bytes(&writer_seed);

        let genesis = sign_genesis(graph, &writer, "w-audit", "r-audit");
        prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::Inserted);
        prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::AlreadyPresent);

        let fetched_gen = store.get_genesis(&genesis.id).unwrap().expect("genesis stored");
        prop_assert_eq!(fetched_gen.id, genesis.id);

        let mut prev = genesis.id;
        for (idx, val) in payloads.iter().enumerate() {
            let seq = u64::try_from(idx + 1).unwrap();
            let entry = JournalEntry {
                journal_id: genesis.id,
                seq,
                prev: vec![prev],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(*val),
            }
            .sign(graph, "audit-ctx", "writer", &writer)
            .unwrap();

            prop_assert_eq!(store.ingest_entry(&entry).unwrap(), IngestOutcome::Inserted);
            prop_assert_eq!(store.ingest_entry(&entry).unwrap(), IngestOutcome::AlreadyPresent);

            let fetched = store.get_entry(&entry.id).unwrap().expect("entry stored");
            prop_assert_eq!(fetched.id, entry.id);
            prop_assert_eq!(fetched.entry.seq, seq);
            prev = entry.id;
        }

        let expected_len = payloads.len();
        let expected_head_seq = u64::try_from(expected_len).unwrap();
        let replay = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        prop_assert_eq!(replay.applied_entries.len(), expected_len);
        prop_assert!(matches!(
            replay.status,
            JournalStatus::Clean { head_seq, .. } if head_seq == expected_head_seq
        ), "expected JournalStatus::Clean");
        store.verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly).unwrap();
    }

    #[test]
    fn unauthorized_spam_entries_are_excluded_from_authorized_successors_and_replay(
        graph_bytes in any::<[u8; 32]>(),
        writer_seed in any::<[u8; 32]>(),
        spam_seeds in prop::collection::vec(any::<[u8; 32]>(), 1..8),
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("spam.redb")).unwrap();
        let graph = LogicalGraphId::new(graph_bytes);
        let writer = SigningKey::from_bytes(&writer_seed);
        let writer_pk = writer.verifying_key().to_bytes();

        let genesis = sign_genesis(graph, &writer, "w-spam", "r-spam");
        store.put_genesis(&genesis).unwrap();

        let e1 = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(1),
        }
        .sign(graph, "audit-ctx", "writer", &writer)
        .unwrap();
        store.ingest_entry(&e1).unwrap();

        for (i, seed) in spam_seeds.into_iter().enumerate() {
            let attacker = SigningKey::from_bytes(&seed);
            if attacker.verifying_key().to_bytes() == writer_pk {
                continue;
            }
            let spam = JournalEntry {
                journal_id: genesis.id,
                seq: 2,
                prev: vec![e1.id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(u64::try_from(i + 100).unwrap()),
            }
            .sign(graph, "audit-ctx", "attacker", &attacker)
            .unwrap();
            store.ingest_entry(&spam).unwrap();
        }

        let e2 = JournalEntry {
            journal_id: genesis.id,
            seq: 2,
            prev: vec![e1.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(2),
        }
        .sign(graph, "audit-ctx", "writer", &writer)
        .unwrap();
        store.ingest_entry(&e2).unwrap();

        let succs = store
            .authorized_successors(&genesis.id, &genesis.genesis.initial_writer_set.writers, &e1.id)
            .unwrap();
        prop_assert_eq!(succs.len(), 1);
        prop_assert_eq!(succs[0].id, e2.id);

        let replay = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        prop_assert_eq!(replay.applied_entries.len(), 2);
        prop_assert!(matches!(
            replay.status,
            JournalStatus::Clean { head_seq: 2, .. }
        ), "expected JournalStatus::Clean");
    }

    #[test]
    fn high_water_pin_persists_across_reopen_and_rejects_rollback(
        graph_bytes in any::<[u8; 32]>(),
        writer_seed in any::<[u8; 32]>(),
        seq_val in 2_u64..1_000,
        acc_hash in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("hw.redb");
        let graph = LogicalGraphId::new(graph_bytes);
        let writer = SigningKey::from_bytes(&writer_seed);
        let genesis = sign_genesis(graph, &writer, "w-hw", "r-hw");
        let hw = JournalHighWater {
            seq: seq_val,
            entry_id: genesis.id,
            chain_acc_hash: acc_hash,
        };
        let lower_hw = JournalHighWater {
            seq: seq_val - 1,
            entry_id: genesis.id,
            chain_acc_hash: acc_hash,
        };

        {
            let store = GraphJournalStore::open(&db_path).unwrap();
            store.put_genesis(&genesis).unwrap();
            store.pin_high_water(&genesis.id, hw.clone()).unwrap();
            prop_assert_eq!(store.get_high_water(&genesis.id).unwrap(), Some(hw.clone()));
            prop_assert!(store.pin_high_water(&genesis.id, lower_hw).is_err());
        }

        let reopened = GraphJournalStore::open(&db_path).unwrap();
        prop_assert_eq!(reopened.get_high_water(&genesis.id).unwrap(), Some(hw));
    }
}
