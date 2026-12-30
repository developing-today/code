//! Property-based audit suite for `id_store::graph_journal_store` (Pass 4, run 105855).
//!
//! Audited module: `pkgs/id/crates/id-store/src/graph_journal_store.rs` (`IDEA-0449`)

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalError, JournalGenesis,
    JournalHighWater, JournalMode, JournalPayload, JournalScope, OpenedJournalEntry,
    OpenedJournalGenesis, WriterSetSpec,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_journal_store::{
    GraphJournalStore, GraphJournalStoreError, IngestOutcome,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn inline_payload(n: u64) -> JournalPayload {
    JournalPayload::InlineCbor(encode_canonical(&Value::UInt(n)).unwrap())
}

fn make_genesis(graph: LogicalGraphId, writer: &SigningKey, run_tag: &str) -> OpenedJournalGenesis {
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: "audit-world".to_owned(),
            run_id: run_tag.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"audit-105855-mod"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 64,
            quorum_m: 0,
            witness_keys: BTreeSet::new(),
        },
    }
    .sign(graph, "audit-ctx", "writer-1", writer)
    .unwrap()
}

fn build_strict_chain(
    graph: LogicalGraphId,
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    len: usize,
) -> Vec<OpenedJournalEntry> {
    let mut entries = Vec::with_capacity(len);
    let mut prev = genesis.id;
    for idx in 1..=len {
        let seq = u64::try_from(idx).unwrap();
        let entry = JournalEntry {
            journal_id: genesis.id,
            seq,
            prev: vec![prev],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_payload(seq),
        }
        .sign(graph, "audit-ctx", "writer-1", writer)
        .unwrap();
        prev = entry.id;
        entries.push(entry);
    }
    entries
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn batch_ingest_is_idempotent_and_replays_exact_tip(
        chain_len in 1usize..=8,
        graph_byte in 1u8..=120,
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("journal.redb")).unwrap();
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let writer = signing_key(1);

        let genesis = make_genesis(graph, &writer, "batch-idempotence");
        prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::Inserted);
        prop_assert_eq!(store.put_genesis(&genesis).unwrap(), IngestOutcome::AlreadyPresent);
        prop_assert_eq!(store.get_genesis(&genesis.id).unwrap().unwrap().id, genesis.id);

        let entries = build_strict_chain(graph, &genesis, &writer, chain_len);
        let first = store.ingest_entries_batch(&entries).unwrap();
        prop_assert!(first.iter().all(|&outcome| outcome == IngestOutcome::Inserted));

        let second = store.ingest_entries_batch(&entries).unwrap();
        prop_assert!(second.iter().all(|&outcome| outcome == IngestOutcome::AlreadyPresent));

        let replay = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap();
        prop_assert_eq!(replay.applied_entries.len(), chain_len);
        prop_assert_eq!(replay.applied_entries.last().unwrap().id, entries.last().unwrap().id);
    }

    #[test]
    fn authorized_successors_filters_out_unauthorized_spam(
        spam_count in 1u8..=12,
        graph_byte in 1u8..=100,
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("spam.redb")).unwrap();
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let writer = signing_key(2);

        let genesis = make_genesis(graph, &writer, "anti-spam");
        store.put_genesis(&genesis).unwrap();

        let authorized_entries = build_strict_chain(graph, &genesis, &writer, 2);
        store.ingest_entries_batch(&authorized_entries).unwrap();

        for idx in 0..spam_count {
            let attacker = signing_key(100u8.saturating_add(idx));
            let spam = JournalEntry {
                journal_id: genesis.id,
                seq: 2,
                prev: vec![authorized_entries[0].id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_payload(9_000 + u64::from(idx)),
            }
            .sign(graph, "audit-ctx", "attacker", &attacker)
            .unwrap();
            prop_assert_eq!(store.ingest_entry(&spam).unwrap(), IngestOutcome::Inserted);
        }

        let writers = BTreeSet::from([writer.verifying_key().to_bytes()]);
        let succ = store
            .authorized_successors(&genesis.id, &writers, &authorized_entries[0].id)
            .unwrap();
        prop_assert_eq!(succ.len(), 1);
        prop_assert_eq!(succ[0].id, authorized_entries[1].id);
    }

    #[test]
    fn high_water_pin_is_monotonic_and_rejects_rollback(
        seqs in prop::collection::vec(0u64..=128, 1..=12),
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("hw.redb")).unwrap();
        let graph = LogicalGraphId::new([0x55; 32]);
        let writer = signing_key(3);
        let genesis = make_genesis(graph, &writer, "high-water");
        store.put_genesis(&genesis).unwrap();

        let mut max_pinned: Option<JournalHighWater> = None;
        for seq in seqs {
            let hw = JournalHighWater {
                seq,
                entry_id: genesis.id,
                chain_acc_hash: *raw_content_id(&seq.to_le_bytes()).digest(),
            };
            match &max_pinned {
                None => {
                    prop_assert!(store.pin_high_water(&genesis.id, hw.clone()).is_ok());
                    max_pinned = Some(hw);
                }
                Some(cur) if seq > cur.seq => {
                    prop_assert!(store.pin_high_water(&genesis.id, hw.clone()).is_ok());
                    max_pinned = Some(hw);
                }
                Some(cur) if seq == cur.seq => {
                    prop_assert!(store.pin_high_water(&genesis.id, hw).is_ok());
                }
                Some(cur) => {
                    let err = store.pin_high_water(&genesis.id, hw).unwrap_err();
                    prop_assert!(matches!(
                        err,
                        GraphJournalStoreError::Journal(JournalError::RollbackDetected { pinned_seq, .. })
                            if pinned_seq == cur.seq
                    ), "expected the asserted refusal");;
                }
            }
            prop_assert_eq!(store.get_high_water(&genesis.id).unwrap(), max_pinned);
        }
    }

    #[test]
    fn bisect_to_seq_with_hops_finds_exact_target_or_none(
        chain_len in 1usize..=8,
        extra_offset in 1u64..=4,
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("bisect.redb")).unwrap();
        let graph = LogicalGraphId::new([0x88; 32]);
        let writer = signing_key(4);
        let genesis = make_genesis(graph, &writer, "bisect");
        store.put_genesis(&genesis).unwrap();

        let entries = build_strict_chain(graph, &genesis, &writer, chain_len);
        store.ingest_entries_batch(&entries).unwrap();
        let tip_id = entries.last().unwrap().id;

        prop_assert!(
            store
                .bisect_to_seq_with_hops(&genesis.id, &tip_id, 0)
                .unwrap()
                .is_none()
        );

        for (idx, expected) in entries.iter().enumerate() {
            let target_seq = u64::try_from(idx + 1).unwrap();
            let (found, _hops) = store
                .bisect_to_seq_with_hops(&genesis.id, &tip_id, target_seq)
                .unwrap()
                .unwrap();
            prop_assert_eq!(found.id, expected.id);
            prop_assert_eq!(found.entry.seq, target_seq);
        }

        let beyond = u64::try_from(chain_len).unwrap() + extra_offset;
        prop_assert!(
            store
                .bisect_to_seq_with_hops(&genesis.id, &tip_id, beyond)
                .unwrap()
                .is_none()
        );
    }
}
