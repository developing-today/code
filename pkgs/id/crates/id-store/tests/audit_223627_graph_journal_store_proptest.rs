//! Property-based audit suite for `id_store::graph_journal_store`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-24T22:36:27Z
//! - Local timestamp: 2026-12-24T16:36:27-06:00 (America/Chicago)
//! - Target module: `pkgs/id/crates/id-store/src/graph_journal_store.rs`
//!
//! Invariants covered:
//! 1. Genesis and strict-chain entry ingestion is idempotent (`Inserted` then
//!    `AlreadyPresent`) and replays cleanly to the exact head sequence.
//! 2. Anti-spam writer-scoped indexing excludes arbitrary unauthorized signer
//!    entries from `authorized_successors` and `open_journal` replay.
//! 3. Persistence across `GraphJournalStore::open` reopen preserves exact
//!    applied entry sequences and clean replay status.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, JournalStatus, OpenedJournalGenesis, WriterSetSpec,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_journal_store::{GraphJournalStore, IngestOutcome};
use proptest::prelude::*;
use tempfile::tempdir;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn inline_cbor(n: u64) -> JournalPayload {
    JournalPayload::InlineCbor(encode_canonical(&Value::UInt(n)).unwrap())
}

fn make_genesis(graph: LogicalGraphId, writer: &SigningKey, run_id: &str) -> OpenedJournalGenesis {
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: "audit-world".to_owned(),
            run_id: run_id.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"audit-app-module"),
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
    .sign(graph, "ctx", "writer", writer)
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn strict_chain_idempotent_ingest_and_reopen_persistence(
        payloads in prop::collection::vec(0u64..10_000, 1..=10),
        writer_seed in 1u8..=100u8,
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("journal.redb");
        let graph = LogicalGraphId::new([writer_seed; 32]);
        let writer = signing_key(writer_seed);
        let genesis = make_genesis(graph, &writer, "run-persist");

        let mut expected_ids = Vec::with_capacity(payloads.len());
        {
            let store = GraphJournalStore::open(&db_path).unwrap();
            prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::Inserted);
            prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::AlreadyPresent);

            let mut prev = genesis.id;
            for (idx, val) in payloads.iter().copied().enumerate() {
                let seq = (idx as u64) + 1;
                let entry = JournalEntry {
                    journal_id: genesis.id,
                    seq,
                    prev: vec![prev],
                    skip_prev: None,
                    writer_set_epoch: 0,
                    payload: inline_cbor(val),
                }
                .sign(graph, "ctx", "writer", &writer)
                .unwrap();

                prop_assert_eq!(store.ingest_entry(&entry).unwrap(), IngestOutcome::Inserted);
                prop_assert_eq!(store.ingest_entry(&entry).unwrap(), IngestOutcome::AlreadyPresent);
                prev = entry.id;
                expected_ids.push(entry.id);
            }

            let replay = store
                .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
                .unwrap();
            prop_assert_eq!(replay.applied_entries.len(), payloads.len());
            let head_seq = payloads.len() as u64;
            prop_assert!(matches!(
                replay.status,
                JournalStatus::Clean { head_seq: h, .. } if h == head_seq
            ), "expected JournalStatus::Clean");
        }

        let reopened = GraphJournalStore::open(&db_path).unwrap();
        let replay = reopened
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        let replayed_ids: Vec<_> = replay.applied_entries.iter().map(|e| e.id).collect();
        prop_assert_eq!(replayed_ids, expected_ids);
    }

    #[test]
    fn anti_spam_unauthorized_signers_excluded_from_successors_and_replay(
        spam_count in 1usize..=16,
        writer_seed in 1u8..=50u8,
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("antispam.redb")).unwrap();
        let graph = LogicalGraphId::new([writer_seed; 32]);
        let writer = signing_key(writer_seed);
        let genesis = make_genesis(graph, &writer, "run-antispam");
        store.put_genesis(&genesis).unwrap();

        let e1 = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(1),
        }
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        store.ingest_entry(&e1).unwrap();

        for i in 0..spam_count {
            let attacker = signing_key(120u8.saturating_add(i as u8));
            let spam = JournalEntry {
                journal_id: genesis.id,
                seq: 2,
                prev: vec![e1.id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(1000 + i as u64),
            }
            .sign(graph, "ctx", "attacker", &attacker)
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
        .sign(graph, "ctx", "writer", &writer)
        .unwrap();
        store.ingest_entry(&e2).unwrap();

        let succs = store
            .authorized_successors(
                &genesis.id,
                &genesis.genesis.initial_writer_set.writers,
                &e1.id,
            )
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
}
