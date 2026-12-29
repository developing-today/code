#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, JournalStatus, OpenedJournalEntry, OpenedJournalGenesis,
    WriterSetSpec,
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

fn build_chain(
    graph: LogicalGraphId,
    writer: &SigningKey,
    world_id: &str,
    run_id: &str,
    len: usize,
) -> (OpenedJournalGenesis, Vec<OpenedJournalEntry>) {
    let genesis = JournalGenesis {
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
    .sign(graph, "audit", "writer", writer)
    .unwrap();

    let mut entries = Vec::with_capacity(len);
    let mut prev_id = genesis.id;
    for seq in 1..=len {
        let entry = JournalEntry {
            journal_id: genesis.id,
            seq: u64::try_from(seq).unwrap(),
            prev: vec![prev_id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(u64::try_from(seq).unwrap()),
        }
        .sign(graph, "audit", "writer", writer)
        .unwrap();
        prev_id = entry.id;
        entries.push(entry);
    }
    (genesis, entries)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_genesis_and_entry_ingestion_idempotent_across_reopen(
        world_id in "[a-z0-9_-]{1,12}",
        run_id in "[a-z0-9_-]{1,12}",
        chain_len in 1usize..=6,
        writer_seed in 1u8..=40,
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("journal.redb");
        let graph = LogicalGraphId::new([writer_seed; 32]);
        let writer = signing_key(writer_seed);
        let (genesis, entries) = build_chain(graph, &writer, &world_id, &run_id, chain_len);

        {
            let store = GraphJournalStore::open(&db_path).unwrap();
            prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::Inserted);
            prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::AlreadyPresent);

            for entry in &entries {
                prop_assert_eq!(store.ingest_entry(entry).unwrap(), IngestOutcome::Inserted);
                prop_assert_eq!(store.ingest_entry(entry).unwrap(), IngestOutcome::AlreadyPresent);
            }
        }

        let reopened = GraphJournalStore::open(&db_path).unwrap();
        let loaded_genesis = reopened.get_genesis(&genesis.id).unwrap().unwrap();
        prop_assert_eq!(loaded_genesis.id, genesis.id);

        for entry in &entries {
            let loaded = reopened.get_entry(&entry.id).unwrap().unwrap();
            prop_assert_eq!(loaded.id, entry.id);
        }

        let replay = reopened
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        prop_assert_eq!(replay.applied_entries.len(), chain_len);
        let expected_head = u64::try_from(chain_len).unwrap();
        prop_assert!(matches!(
            replay.status,
            JournalStatus::Clean { head_seq, .. } if head_seq == expected_head
        ), "expected JournalStatus::Clean");
    }

    #[test]
    fn prop_anti_spam_index_isolates_authorized_successors_from_attackers(
        spam_count in 1u8..=12,
        writer_seed in 1u8..=20,
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("spam.redb")).unwrap();
        let graph = LogicalGraphId::new([0x55; 32]);
        let writer = signing_key(writer_seed);
        let (genesis, entries) = build_chain(graph, &writer, "w", "r", 2);

        store.put_genesis(&genesis).unwrap();
        store.ingest_entry(&entries[0]).unwrap();

        for i in 0..spam_count {
            let attacker = signing_key(100u8.wrapping_add(i));
            let spam = JournalEntry {
                journal_id: genesis.id,
                seq: 2,
                prev: vec![entries[0].id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(u64::from(i) + 1000),
            }
            .sign(graph, "audit", "attacker", &attacker)
            .unwrap();
            store.ingest_entry(&spam).unwrap();
        }

        store.ingest_entry(&entries[1]).unwrap();

        let succs = store
            .authorized_successors(
                &genesis.id,
                &genesis.genesis.initial_writer_set.writers,
                &entries[0].id,
            )
            .unwrap();
        prop_assert_eq!(succs.len(), 1);
        prop_assert_eq!(succs[0].id, entries[1].id);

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
    fn prop_batch_ingest_matches_single_ingest_and_order_independence(
        chain_len in 1usize..=5,
        writer_seed in 21u8..=60,
    ) {
        let dir = tempdir().unwrap();
        let store_single = GraphJournalStore::open(dir.path().join("single.redb")).unwrap();
        let store_batch = GraphJournalStore::open(dir.path().join("batch.redb")).unwrap();
        let graph = LogicalGraphId::new([0x77; 32]);
        let writer = signing_key(writer_seed);
        let (genesis, entries) = build_chain(graph, &writer, "bw", "br", chain_len);

        store_single.put_genesis(&genesis).unwrap();
        for entry in &entries {
            store_single.ingest_entry(entry).unwrap();
        }

        store_batch.put_genesis(&genesis).unwrap();
        let mut reversed = entries.clone();
        reversed.reverse();
        store_batch.ingest_entries_batch(&reversed).unwrap();

        let r_single = store_single
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        let r_batch = store_batch
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();

        let ids_single: Vec<_> = r_single.applied_entries.iter().map(|e| e.id).collect();
        let ids_batch: Vec<_> = r_batch.applied_entries.iter().map(|e| e.id).collect();
        prop_assert_eq!(ids_single, ids_batch);
        prop_assert_eq!(r_single.status, r_batch.status);
    }
}
