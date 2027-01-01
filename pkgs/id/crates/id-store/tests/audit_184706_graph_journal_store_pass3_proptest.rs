//! Pass-3 property-based audit tests for `id_store::graph_journal_store`.
//!
//! Covers `put_genesis` / `ingest_entry` idempotence and `verify_integrity`,
//! `StrictChain` replay length and `JournalStatus::Clean`, unauthorized-writer
//! isolation in `authorized_successors` and `open_journal`, batch vs sequential
//! ingest equivalence, and `bisect_to_seq` target lookup.
//!
//! Refs #4405.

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

fn inline_cbor(n: u64) -> JournalPayload {
    JournalPayload::InlineCbor(encode_canonical(&Value::UInt(n)).unwrap())
}

fn build_chain(
    graph_byte: u8,
    writer_byte: u8,
    len: usize,
) -> (
    LogicalGraphId,
    SigningKey,
    OpenedJournalGenesis,
    Vec<OpenedJournalEntry>,
) {
    let graph = LogicalGraphId::new([graph_byte; 32]);
    let writer = SigningKey::from_bytes(&[writer_byte; 32]);
    let genesis = JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("w-{graph_byte}"),
            run_id: format!("r-{writer_byte}"),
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
    .sign(graph, "audit", "writer", &writer)
    .unwrap();

    let mut entries = Vec::with_capacity(len);
    let mut prev_id = genesis.id;
    for seq in 1..=(len as u64) {
        let entry = JournalEntry {
            journal_id: genesis.id,
            seq,
            prev: vec![prev_id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(seq * 10 + u64::from(graph_byte)),
        }
        .sign(graph, "audit", "writer", &writer)
        .unwrap();
        prev_id = entry.id;
        entries.push(entry);
    }
    (graph, writer, genesis, entries)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10))]

    /// `put_genesis` and `ingest_entry` are idempotent on replay, round-trip
    /// through `get_genesis` / `get_entry`, and pass `verify_integrity`.
    #[test]
    fn genesis_and_entry_ingest_idempotence_and_verify_integrity(
        graph_byte in 1_u8..200_u8,
        writer_byte in 1_u8..200_u8,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("j.redb")).unwrap();
        let (_graph, _writer, genesis, entries) = build_chain(graph_byte, writer_byte, 2);

        prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::Inserted);
        prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::AlreadyPresent);
        prop_assert_eq!(store.get_genesis(&genesis.id).unwrap().unwrap().id, genesis.id);

        for entry in &entries {
            prop_assert_eq!(store.ingest_entry(entry).unwrap(), IngestOutcome::Inserted);
            prop_assert_eq!(store.ingest_entry(entry).unwrap(), IngestOutcome::AlreadyPresent);
            prop_assert_eq!(store.get_entry(&entry.id).unwrap().unwrap().id, entry.id);
        }

        prop_assert!(store.verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly).is_ok());
    }

    /// Replaying a linear `StrictChain` of `1..=5` entries via `open_journal`
    /// produces `JournalStatus::Clean { head_seq: n, .. }` with `n` applied entries.
    #[test]
    fn strict_chain_replay_applies_exact_sequence_length(
        graph_byte in 1_u8..200_u8,
        writer_byte in 1_u8..200_u8,
        chain_len in 1_usize..=5_usize,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("chain.redb")).unwrap();
        let (_graph, _writer, genesis, entries) = build_chain(graph_byte, writer_byte, chain_len);

        store.put_genesis(&genesis).unwrap();
        for entry in &entries {
            store.ingest_entry(entry).unwrap();
        }

        let replay = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        prop_assert_eq!(replay.applied_entries.len(), chain_len);
        let expected_seq = chain_len as u64;
        prop_assert!(matches!(
            replay.status,
            JournalStatus::Clean { head_seq, .. } if head_seq == expected_seq
        ), "expected Clean");
    }

    /// Entries signed by unauthorized keys never appear in `authorized_successors`
    /// and cannot perturb `open_journal` replay.
    #[test]
    fn unauthorized_entries_are_excluded_from_successors_and_replay(
        graph_byte in 1_u8..200_u8,
        writer_byte in 1_u8..100_u8,
        attacker_count in 1_u8..=8_u8,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("spam.redb")).unwrap();
        let (graph, _writer, genesis, entries) = build_chain(graph_byte, writer_byte, 2);

        store.put_genesis(&genesis).unwrap();
        store.ingest_entry(&entries[0]).unwrap();

        for offset in 1..=attacker_count {
            let attacker = SigningKey::from_bytes(&[writer_byte.wrapping_add(100).wrapping_add(offset); 32]);
            let spam = JournalEntry {
                journal_id: genesis.id,
                seq: 2,
                prev: vec![entries[0].id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(u64::from(offset)),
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
    }

    /// `ingest_entries_batch` yields the exact same `open_journal` replay result
    /// as sequential `ingest_entry` calls.
    #[test]
    fn ingest_entries_batch_matches_sequential_ingest(
        graph_byte in 1_u8..200_u8,
        writer_byte in 1_u8..200_u8,
        chain_len in 1_usize..=4_usize,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let seq_store = GraphJournalStore::open(dir.path().join("seq.redb")).unwrap();
        let batch_store = GraphJournalStore::open(dir.path().join("batch.redb")).unwrap();
        let (_graph, _writer, genesis, entries) = build_chain(graph_byte, writer_byte, chain_len);

        seq_store.put_genesis(&genesis).unwrap();
        for e in &entries {
            seq_store.ingest_entry(e).unwrap();
        }

        batch_store.put_genesis(&genesis).unwrap();
        let outcomes = batch_store.ingest_entries_batch(&entries).unwrap();
        prop_assert_eq!(outcomes.len(), entries.len());
        prop_assert!(outcomes.iter().all(|o| *o == IngestOutcome::Inserted));

        let r_seq = seq_store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        let r_batch = batch_store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        prop_assert_eq!(r_seq.applied_entries.len(), r_batch.applied_entries.len());
        prop_assert_eq!(r_seq.status, r_batch.status);
    }

    /// `bisect_to_seq` returns the exact entry at any valid sequence `1..=len`.
    #[test]
    fn bisect_to_seq_locates_exact_entry(
        graph_byte in 1_u8..200_u8,
        writer_byte in 1_u8..200_u8,
        chain_len in 1_usize..=5_usize,
        target_idx in any::<prop::sample::Index>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("bisect.redb")).unwrap();
        let (_graph, _writer, genesis, entries) = build_chain(graph_byte, writer_byte, chain_len);

        store.put_genesis(&genesis).unwrap();
        store.ingest_entries_batch(&entries).unwrap();

        let idx = target_idx.index(entries.len());
        let target_seq = (idx as u64) + 1;
        let tip_id = entries[entries.len() - 1].id;
        let found = store
            .bisect_to_seq(&genesis.id, &tip_id, target_seq)
            .unwrap()
            .unwrap();
        prop_assert_eq!(found.id, entries[idx].id);
        prop_assert_eq!(found.entry.seq, target_seq);
    }
}
